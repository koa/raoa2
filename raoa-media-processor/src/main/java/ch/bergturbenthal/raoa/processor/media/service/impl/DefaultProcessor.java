package ch.bergturbenthal.raoa.processor.media.service.impl;

import ch.bergturbenthal.raoa.elastic.model.AlbumEntryData;
import ch.bergturbenthal.raoa.elastic.repository.AlbumDataEntryRepository;
import ch.bergturbenthal.raoa.libs.properties.Properties;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.AsyncService;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.ThumbnailFilenameService;
import ch.bergturbenthal.raoa.libs.util.TikaUtil;
import ch.bergturbenthal.raoa.processor.media.properties.JobProperties;
import ch.bergturbenthal.raoa.processor.media.service.Processor;
import com.adobe.internal.xmp.XMPMeta;
import com.adobe.internal.xmp.XMPMetaFactory;
import com.drew.lang.Charsets;
import lombok.Cleanup;
import lombok.extern.slf4j.Slf4j;
import org.apache.commons.imaging.Imaging;
import org.apache.commons.imaging.ImagingException;
import org.apache.commons.imaging.common.ImageMetadata;
import org.apache.commons.imaging.formats.jpeg.JpegImageMetadata;
import org.apache.commons.imaging.formats.jpeg.exif.ExifRewriter;
import org.apache.commons.imaging.formats.tiff.constants.TiffTagConstants;
import org.apache.commons.imaging.formats.tiff.write.TiffOutputDirectory;
import org.apache.commons.imaging.formats.tiff.write.TiffOutputField;
import org.apache.commons.imaging.formats.tiff.write.TiffOutputSet;
import org.apache.tika.io.TikaInputStream;
import org.apache.tika.metadata.HttpHeaders;
import org.apache.tika.metadata.Metadata;
import org.apache.tika.parser.AutoDetectParser;
import org.apache.tika.sax.BodyContentHandler;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.lib.ObjectStream;
import org.eclipse.jgit.treewalk.filter.NotTreeFilter;
import org.eclipse.jgit.treewalk.filter.OrTreeFilter;
import org.eclipse.jgit.treewalk.filter.PathFilter;
import org.eclipse.jgit.treewalk.filter.TreeFilter;
import org.jetbrains.annotations.NotNull;
import org.springframework.stereotype.Service;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;
import reactor.util.function.Tuple2;
import reactor.util.function.Tuples;

import javax.imageio.ImageIO;
import java.awt.*;
import java.awt.geom.AffineTransform;
import java.awt.image.BufferedImage;
import java.io.BufferedOutputStream;
import java.io.BufferedReader;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.URLDecoder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.text.NumberFormat;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Optional;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Function;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import java.util.stream.Stream;

@Slf4j
@Service
public class DefaultProcessor implements Processor {
    private static final Set<String> RAW_ENDINGS = Set.of(".nef", ".dng", ".cr2", ".crw", ".cr3");
    private static Pattern HEIGHT_ERROR_PATTERN = Pattern.compile("height not divisible by 2 \\(([0-9]+)x([0-9]+)\\)$");
    private static final boolean HAS_DCRAW = hasDcraw();
    private static final Object dcrawLock = new Object();

    private final JobProperties jobProperties;
    private final AlbumList albumList;
    private final AsyncService asyncService;
    private final AutoDetectParser parser;
    private final ThumbnailFilenameService thumbnailFilenameService;
    private final AlbumDataEntryRepository albumDataEntryRepository;
    private final Properties properties;
    private final VideoEncoding videoEncoding;

    public DefaultProcessor(final JobProperties jobProperties, final AlbumList albumList,
            final AsyncService asyncService, final ThumbnailFilenameService thumbnailFilenameService,
            final AlbumDataEntryRepository albumDataEntryRepository, final Properties properties,
            final VideoEncoding videoEncoding) {
        this.videoEncoding = videoEncoding;
        this.jobProperties = jobProperties;
        this.albumList = albumList;
        this.asyncService = asyncService;
        this.thumbnailFilenameService = thumbnailFilenameService;
        this.albumDataEntryRepository = albumDataEntryRepository;
        this.properties = properties;
        parser = new AutoDetectParser();
    }

    private static boolean hasDcraw() {
        try {
            final Process process = Runtime.getRuntime().exec(new String[] { "dcraw" });
            process.waitFor();
            return true;
        } catch (IOException | InterruptedException ex) {
            log.warn("dcraw not found", ex);
            return false;
        }
    }

    public static Tuple2<BufferedImage, Boolean> loadImage(File file) throws IOException {
        final String lowerFilename = file.getName().toLowerCase();
        if (lowerFilename.length() > 4) {
            final String ending = lowerFilename.substring(lowerFilename.length() - 4);
            if (HAS_DCRAW && RAW_ENDINGS.contains(ending)) {
                synchronized (dcrawLock) {
                    final Process process = Runtime.getRuntime()
                            .exec(new String[] { "dcraw", "-c", file.getAbsolutePath() });
                    final InputStream inputStream = process.getInputStream();
                    return Tuples.of(ImageIO.read(inputStream), true);
                }
            }
        }
        return Tuples.of(ImageIO.read(file), false);
    }

    private static TiffOutputSet copy(final TiffOutputSet in) throws ImagingException {
        final TiffOutputSet out = new TiffOutputSet(in.byteOrder);
        for (TiffOutputDirectory inDir : in.getDirectories()) {
            final TiffOutputDirectory outDir = new TiffOutputDirectory(inDir.getType(), in.byteOrder);
            out.addDirectory(outDir);
            for (TiffOutputField inField : inDir.getFields()) {
                outDir.add(inField);
            }
        }
        return out;
    }

    private static TreeFilter findAny(final List<TreeFilter> filters) {
        if (filters.isEmpty()) {
            return NotTreeFilter.create(TreeFilter.ALL);
        }
        if (filters.size() == 1)
            return filters.get(0);
        return OrTreeFilter.create(filters);
    }

    @Override
    public boolean run() {
        final UUID albumId = jobProperties.getRepository();
        final Set<String> jobFiles = jobProperties.getFiles();
        return Boolean.TRUE.equals(albumList.getAlbum(albumId)
                .flatMap(ga -> ga
                        .listFiles(findAny(jobFiles.stream().map(s1 -> URLDecoder.decode(s1, Charsets.UTF_8))
                                .map(filename1 -> filename1 + ".xmp").map(PathFilter::create)
                                .collect(Collectors.toUnmodifiableList())))
                        .collectMap(GitAccess.GitFileEntry::getNameString, Function.identity())
                        .doOnNext(metadatafiles -> {
                            log.info("found {} metadata files for {}", metadatafiles.size(), jobFiles.size());
                        })
                        .flatMap(metadataFiles -> ga
                                .listFiles(findAny(jobFiles.stream().map(s -> URLDecoder.decode(s, Charsets.UTF_8))
                                        .map(PathFilter::create).collect(Collectors.toUnmodifiableList())))
                                .flatMap(contentFile -> {
                                    final String filename = contentFile.getNameString();
                                    final String metadataFilename = filename + ".xmp";
                                    return Mono.zip(readFileEntryToTemp(ga, contentFile)
                                            .flatMap(entry -> asyncService.asyncMono(() -> {
                                                BodyContentHandler handler = new BodyContentHandler();
                                                Metadata metadata = new Metadata();

                                                final Path path = entry.getT2().toPath();
                                                try (final TikaInputStream inputStream = TikaInputStream.get(path)) {
                                                    parser.parse(inputStream, handler, metadata);
                                                    return metadata;
                                                }
                                            }).map(metadata -> Tuples.of(entry.getT1(), entry.getT2(), metadata))),
                                            Mono.justOrEmpty(metadataFiles.get(metadataFilename))
                                                    .map(GitAccess.GitFileEntry::getFileId)
                                                    .flatMap(entry -> ga.readObject(entry)
                                                            .flatMap(loader -> asyncService.asyncMono(() -> {
                                                                try (final ObjectStream stream = loader.openStream()) {
                                                                    return XMPMetaFactory.parse(stream);
                                                                }
                                                            })).map(meta -> Tuples.of(Optional.of(entry),
                                                                    Optional.of(meta)))
                                                            .onErrorResume(ex -> {
                                                                log.warn("Cannot read file " + metadataFilename, ex);
                                                                return Mono.empty();
                                                            }))
                                                    .defaultIfEmpty(Tuples.of(Optional.empty(), Optional.empty())))
                                            .map(t -> Tuples.of(t.getT1().getT1(), t.getT1().getT2(), t.getT1().getT3(),
                                                    t.getT2().getT1(), t.getT2().getT2()))
                                            .filterWhen(params -> {
                                                final Metadata metadata = params.getT3();
                                                final ObjectId imageFileId = params.getT1().getFileId();
                                                final String contentType = metadata.get(HttpHeaders.CONTENT_TYPE);
                                                final Stream<ThumbnailFilenameService.FileAndScale> fileAndScaleStream = thumbnailFilenameService
                                                        .listThumbnailsOf(albumId, imageFileId);
                                                if (contentType.startsWith("image")) {
                                                    final List<ThumbnailFilenameService.FileAndScale> missingThumbnails = fileAndScaleStream
                                                            .filter(fas -> !fas.getFile().exists())
                                                            .collect(Collectors.toList());
                                                    if (!missingThumbnails.isEmpty()) {
                                                        log.info("Scaling " + filename + " to sizes "
                                                                + missingThumbnails.stream().map(
                                                                        ThumbnailFilenameService.FileAndScale::getSize)
                                                                        .map(Object::toString)
                                                                        .collect(Collectors.joining(", ")));
                                                        return asyncService.asyncMono(() -> {
                                                            final File mediaFile = params.getT2();

                                                            final ImageMetadata imageMetadata = Imaging
                                                                    .getMetadata(mediaFile);

                                                            final Optional<TiffOutputSet> tiffOutputSet;
                                                            if (imageMetadata instanceof JpegImageMetadata) {
                                                                tiffOutputSet = Optional.ofNullable(
                                                                        ((JpegImageMetadata) imageMetadata).getExif())
                                                                        .map(m -> {
                                                                            try {
                                                                                return m.getOutputSet();
                                                                            } catch (ImagingException e) {
                                                                                throw new RuntimeException(e);
                                                                            }
                                                                        });
                                                                /*
                                                                 * } else if (imageMetadata instanceof
                                                                 * TiffImageMetadata) { tiffOutputSet =
                                                                 * Optional.ofNullable( ((TiffImageMetadata)
                                                                 * imageMetadata) .getOutputSet());
                                                                 */
                                                            } else
                                                                tiffOutputSet = Optional.empty();

                                                            final Tuple2<BufferedImage, Boolean> loadedImage = loadImage(
                                                                    mediaFile);
                                                            final int orientation = loadedImage.getT2() ? 1
                                                                    : TikaUtil.extractOrientation(metadata);
                                                            return createImageThumbnails(albumId, imageFileId,
                                                                    loadedImage.getT1(), tiffOutputSet,
                                                                    missingThumbnails, orientation);
                                                        });
                                                    }
                                                } else if (contentType.startsWith("video")
                                                        || contentType.equals("application/x-matroska")) {
                                                    final List<ThumbnailFilenameService.FileAndScale> missingThumbnails = fileAndScaleStream
                                                            .filter(fas -> !fas.getFile().exists()
                                                                    || fas.hasVideo() && !fas.getVideoFile().exists())
                                                            .collect(Collectors.toList());
                                                    if (!missingThumbnails.isEmpty())
                                                        return createVideoThumbnails(params.getT1().getNameString(),
                                                                params.getT2(), metadata, missingThumbnails);
                                                }
                                                return Mono.just(true);
                                            }).flatMap(params -> {
                                                final Metadata metadata = params.getT3();
                                                final ObjectId imageFileId = params.getT1().getFileId();
                                                final Optional<ObjectId> xmpFileId = params.getT4();
                                                final Optional<XMPMeta> xmpMeta = params.getT5();
                                                return albumDataEntryRepository
                                                        .save(AlbumEntryData.createAlbumEntry(albumId, imageFileId,
                                                                params.getT1().getNameString(), metadata, xmpFileId,
                                                                xmpMeta, properties.getTimeZone()))
                                                        .doOnNext(f -> log.info("stored " + filename));
                                            });
                                }, 1).count().map(processedCount -> jobFiles.size() == processedCount.intValue())))
                .onErrorResume(ex -> {
                    log.error("Cannot process " + jobProperties, ex);
                    return Mono.just(Boolean.FALSE);
                }).block());
    }

    private Mono<Tuple2<GitAccess.GitFileEntry, File>> readFileEntryToTemp(final GitAccess ga,
            final GitAccess.GitFileEntry fileEntry) {
        return ga.readObject(fileEntry.getFileId()).flatMap(loader -> asyncService.asyncMono(() -> {
            final File tempFile = File.createTempFile("tmp", fileEntry.getNameString().replace('/', '_'));
            try (final FileOutputStream os = new FileOutputStream(tempFile)) {
                loader.copyTo(os);
            }
            return Tuples.of(fileEntry, tempFile);
        }));
    }

    private boolean createImageThumbnails(final UUID albumId, final ObjectId entryId, final BufferedImage image,
            final Optional<TiffOutputSet> optionalTiffOutputSet,
            final Collection<ThumbnailFilenameService.FileAndScale> remainingFiles, final int orientation)
            throws IOException {
        final int width = image.getWidth();
        final int height = image.getHeight();
        int maxLength = Math.max(width, height);
        final Stream<ThumbnailFilenameService.FileAndScale> s = thumbnailFilenameService.listThumbnailsOf(albumId,
                entryId);
        for (ThumbnailFilenameService.FileAndScale fileAndScale : remainingFiles) {
            int size = fileAndScale.getSize();
            File targetFile = fileAndScale.getFile();

            if (targetFile.exists())
                continue;
            {
                // log.info("Scale " + filename + " to " + size);
                final File parentDir = targetFile.getParentFile();
                if (!parentDir.exists()) {
                    if (!parentDir.mkdirs())
                        return false;
                }
                final File tempFile = new File(parentDir, UUID.randomUUID().toString());
                try {
                    AffineTransform t = new AffineTransform();
                    final boolean flip;
                    double scale = size * 1.0 / maxLength;
                    switch (orientation) {
                        default:
                        case 1:
                            flip = false;
                            break;
                        case 2: // Flip X
                            flip = false;
                            t.scale(-1.0, 1.0);
                            t.translate(-width * scale, 0);
                            break;
                        case 3: // PI rotation
                            flip = false;
                            t.translate(width * scale, height * scale);
                            t.quadrantRotate(2);
                            break;
                        case 4: // Flip Y
                            flip = false;
                            t.scale(1.0, -1.0);
                            t.translate(0, -height * scale);
                            break;
                        case 5: // - PI/2 and Flip X
                            flip = true;
                            t.quadrantRotate(3);
                            t.scale(-1.0, 1.0);
                            break;
                        case 6: // -PI/2 and -width
                            flip = true;
                            t.translate(height * scale, 0);
                            t.quadrantRotate(1);
                            break;
                        case 7: // PI/2 and Flip
                            flip = true;
                            t.scale(-1.0, 1.0);
                            t.translate(-height * scale, 0);
                            t.translate(0, width * scale);
                            t.quadrantRotate(3);
                            break;
                        case 8: // PI / 2
                            flip = true;
                            t.translate(0, width * scale);
                            t.quadrantRotate(3);
                            break;
                    }
                    t.scale(scale, scale);
                    int targetWith;
                    int targetHeight;
                    if (flip) {
                        targetWith = (int) (height * scale);
                        targetHeight = (int) (width * scale);
                    } else {
                        targetWith = (int) (width * scale);
                        targetHeight = (int) (height * scale);
                    }
                    BufferedImage targetImage = new BufferedImage(targetWith, targetHeight, BufferedImage.TYPE_INT_RGB);
                    Graphics2D graphics = targetImage.createGraphics();
                    graphics.setTransform(t);
                    graphics.drawImage(image, 0, 0, null);
                    graphics.dispose();
                    // log.info("write temp: " +
                    // tempFile);

                    if (optionalTiffOutputSet.isPresent()) {
                        final TiffOutputSet tiffOutputSet = copy(optionalTiffOutputSet.get());

                        final TiffOutputDirectory tiffOutputDirectory = tiffOutputSet.getRootDirectory();
                        if (tiffOutputDirectory != null) {
                            tiffOutputDirectory.removeField(TiffTagConstants.TIFF_TAG_ORIENTATION);
                            tiffOutputDirectory.add(TiffTagConstants.TIFF_TAG_ORIENTATION,
                                    (short) TiffTagConstants.ORIENTATION_VALUE_HORIZONTAL_NORMAL);
                        }

                        final ByteArrayOutputStream baos = new ByteArrayOutputStream();
                        final boolean writeOk = ImageIO.write(targetImage, "jpg", baos);
                        if (writeOk) {
                            {
                                @Cleanup
                                final OutputStream os = new BufferedOutputStream(new FileOutputStream(tempFile),
                                        256 * 1024);
                                new ExifRewriter().updateExifMetadataLossless(baos.toByteArray(), os, tiffOutputSet);
                            }
                            if (!tempFile.renameTo(targetFile))
                                return false;
                        }
                    } else {
                        final boolean writeOk = ImageIO.write(targetImage, "jpg", tempFile);
                        if (writeOk) {
                            if (!tempFile.renameTo(targetFile))
                                return false;
                        }
                    }
                } finally {
                    // log.info("delete " + tempFile);
                    tempFile.delete();
                    // log.info("written: " + targetFile);
                }
            }
        }
        return true;
    }

    /** Size of a video for the target size: never larger than the source; without a size the width is the target. */
    static String videoScale(final int size, final Optional<Integer> width, final Optional<Integer> height) {
        return width.flatMap(w -> height.map(h -> {
            int targetLength = Math.min(size, Math.max(w, h));
            int adjustedLength = targetLength - targetLength % 2;
            if (w > h) {
                int targetHeight = targetLength * h / w;
                return adjustedLength + ":" + (targetHeight - targetHeight % 2);
            } else {
                int targetWidth = targetLength * w / h;
                return (targetWidth - targetWidth % 2) + ":" + adjustedLength;
            }
        })).orElse(size + ":-1");
    }

    /** Width and height of the first video stream as ffprobe sees it (empty if it cannot be read). */
    static Optional<int[]> probeVideoSize(final File file) {
        try {
            final Process process = new ProcessBuilder("ffprobe", "-v", "error", "-select_streams", "v:0",
                    "-show_entries", "stream=width,height", "-of", "csv=p=0:s=x", file.getAbsolutePath())
                            .redirectErrorStream(false).start();
            process.getOutputStream().close();
            process.getErrorStream().close();
            final String output = new String(process.getInputStream().readAllBytes(), StandardCharsets.UTF_8).trim();
            if (!process.waitFor(30, TimeUnit.SECONDS)) {
                process.destroyForcibly();
                return Optional.empty();
            }
            final String[] parts = output.lines().findFirst().orElse("").split("x");
            if (process.exitValue() != 0 || parts.length != 2)
                return Optional.empty();
            final int w = Integer.parseInt(parts[0].trim());
            final int h = Integer.parseInt(parts[1].trim());
            return w > 0 && h > 0 ? Optional.of(new int[] { w, h }) : Optional.empty();
        } catch (IOException | NumberFormatException ex) {
            log.warn("Cannot probe the size of " + file, ex);
            return Optional.empty();
        } catch (InterruptedException ex) {
            Thread.currentThread().interrupt();
            return Optional.empty();
        }
    }

    private Mono<Boolean> createVideoThumbnails(final String filename, final File file, final Metadata metadata,
            final List<ThumbnailFilenameService.FileAndScale> missingOutputs) {
        for (final String name : metadata.names()) {
            log.info(name + ": " + metadata.get(name));
        }
        final Optional<String> thumbnailPos = TikaUtil.extractVideoDuration(metadata).map(duration -> {
            final double thumbnailPosNumber = duration.toSeconds() / 3.0;
            final NumberFormat numberInstance = NumberFormat.getNumberInstance();
            numberInstance.setMaximumFractionDigits(3);
            numberInstance.setMinimumFractionDigits(3);
            return numberInstance.format(thumbnailPosNumber);
        });

        // Tika does not know the size of every container (seen with mkv): without it a 1080p video was scaled up to
        // 3200 pixels and took hours, so ask ffprobe before giving up
        Optional<Integer> width = TikaUtil.extractTargetWidth(metadata);
        Optional<Integer> height = TikaUtil.extractTargetHeight(metadata);
        if (width.isEmpty() || height.isEmpty()) {
            final Optional<int[]> probed = probeVideoSize(file);
            if (probed.isPresent()) {
                width = Optional.of(probed.get()[0]);
                height = Optional.of(probed.get()[1]);
            }
        }
        log.info("Video size: " + width + "x" + height);
        final Optional<Integer> videoWidth = width;
        final Optional<Integer> videoHeight = height;

        return Flux.fromIterable(missingOutputs).flatMap(fileAndScale -> {
            final String scale = videoScale(fileAndScale.getSize(), videoWidth, videoHeight);

            final File imgTargetFile = fileAndScale.getFile();

            final File videoTargetFile = fileAndScale.getVideoFile();
            final Mono<Tuple2<ExecuteResult, Boolean>> imgResult;
            if (imgTargetFile.exists())
                imgResult = Mono.empty();
            else {
                if (!imgTargetFile.getParentFile().exists())
                    imgTargetFile.getParentFile().mkdirs();
                final File tempFile = new File(imgTargetFile.getParentFile(), imgTargetFile.getName() + "-tmp.jpg");

                final List<String> cmd = new ArrayList<>(List.of("ffmpeg", "-y", "-i", file.getAbsolutePath()));
                thumbnailPos.ifPresent(pos -> cmd.addAll(List.of("-ss", pos)));
                cmd.addAll(List.of("-vframes", "1", "-vf", "scale=" + scale, tempFile.getAbsolutePath()));
                imgResult = Mono.defer(() -> {
                    final String[] cmdarray = cmd.toArray(new String[0]);
                    return execute(cmdarray)
                            // .log("thumb " + scale)
                            .map(r -> {
                                if (r.code() == 0) {
                                    return Tuples.of(r, tempFile.renameTo(imgTargetFile));
                                } else {
                                    tempFile.delete();
                                    return Tuples.of(r, false);
                                }
                            }).timeout(Duration.ofHours(1));
                }
                // .log("img " + scale)
                );
            }
            // the smallest size is a still image only: the client plays a video in the single view, at 800 and more
            final Mono<Tuple2<ExecuteResult, Boolean>> videoResult = !fileAndScale.hasVideo() ? Mono.empty()
                    : scaleVideo(file, videoTargetFile, null, scale).flatMap(t -> {
                        if (t.getT1().adjustDimension() != null) {
                            return scaleVideo(file, videoTargetFile, t.getT1().adjustDimension(), scale);
                        }
                        return Mono.just(t);
                    });

            return Flux.concat(imgResult, videoResult).map(Tuple2::getT2).all(ok -> ok).defaultIfEmpty(true)
            // .log("all :" + targetLength)
            ;
        }, 1).all(ok -> ok)
        // .log("all")
        ;
    }

    private @NotNull Mono<Tuple2<ExecuteResult, Boolean>> scaleVideo(final File file, final File videoTargetFile,
            final AdjustDimension adjustDimension, final String scale) {
        final Mono<Tuple2<ExecuteResult, Boolean>> videoResult;
        if (videoTargetFile.exists())
            videoResult = Mono.empty();
        else {
            final File tempFile = new File(videoTargetFile.getParentFile(), videoTargetFile.getName() + "-tmp.mp4");
            final String targetScale = adjustDimension == null ? scale
                    : (adjustDimension.width() + ":" + adjustDimension.height());
            videoResult = Mono.defer(() -> {
                final VideoEncoding.Plan plan = videoEncoding.plan(file, tempFile, targetScale);
                return encodeVideo(plan, file).flatMap(r -> {
                    if (r.code() == 0 || !plan.encoder().isHardware()) {
                        return Mono.just(r);
                    }
                    // the hardware encoder did not work for this video: do it in software
                    tempFile.delete();
                    log.warn("[hwenc] {} failed with exit code {} for {}, retrying in software. stderr tail:\n{}",
                            plan.encoder(), r.code(), file.getName(), r.stdErrTail());
                    videoEncoding.record(plan.encoder() + " failed with exit code " + r.code() + " for "
                            + file.getName() + ", command: " + String.join(" ", plan.command())
                            + ", retrying in software. stderr tail:\n" + r.stdErrTail());
                    videoEncoding.failed(plan.encoder());
                    return encodeVideo(videoEncoding.softwarePlan(file, tempFile, targetScale), file);
                });
            }).map(r -> {
                if (r.code() == 0) {
                    return Tuples.of(r, tempFile.renameTo(videoTargetFile));
                } else {
                    tempFile.delete();
                    return Tuples.of(r, false);
                }
            }).timeout(Duration.ofHours(5));
        }
        return videoResult;
    }

    private Mono<ExecuteResult> encodeVideo(final VideoEncoding.Plan plan, final File source) {
        final long start = System.nanoTime();
        final Duration stallTimeout = plan.encoder().isHardware() ? videoEncoding.stallTimeout() : null;
        return execute(plan.command().toArray(new String[0]), stallTimeout).doOnNext(r -> {
            final long millis = (System.nanoTime() - start) / 1_000_000;
            if (plan.encoder() != VideoEncoding.Encoder.LEGACY) {
                final File output = new File(plan.command().get(plan.command().size() - 1));
                log.info("[hwenc] encoder={} exit={} took={} ms source={} ({} bytes) output={} bytes", plan.encoder(),
                        r.code(), millis, source.getName(), source.length(), output.length());
                videoEncoding.record("encoder=" + plan.encoder() + " exit=" + r.code() + " took=" + millis
                        + " ms source=" + source.getName() + " (" + source.length() + " bytes) output="
                        + output.length() + " bytes command: " + String.join(" ", plan.command()));
            }
            if (r.code() == 0) {
                videoEncoding.succeeded(plan.encoder());
            }
        });
    }

    private Mono<ExecuteResult> execute(final String[] cmdarray) {
        return execute(cmdarray, null);
    }

    /**
     * @param stallTimeout
     *            kill the process when it writes nothing to stderr for this long (ffmpeg reports its progress twice a
     *            second), or {@code null} to wait for it
     */
    private Mono<ExecuteResult> execute(final String[] cmdarray, final Duration stallTimeout) {
        try {
            final long startTime = System.nanoTime();
            final Process process = Runtime.getRuntime().exec(cmdarray);
            final java.util.concurrent.atomic.AtomicLong lastOutput = new java.util.concurrent.atomic.AtomicLong(
                    System.nanoTime());
            // ffmpeg prints nothing while it moves the moov atom to the front (+faststart): it rewrites the whole file
            // then, which takes minutes for a big one, and that is no stall
            final java.util.concurrent.atomic.AtomicBoolean rewriting = new java.util.concurrent.atomic.AtomicBoolean();
            if (stallTimeout != null) {
                watchForStall(process, cmdarray, stallTimeout, lastOutput, rewriting);
            }
            final StringBuffer stdOutBuffer = new StringBuffer();
            final StringBuffer stdErrBuffer = new StringBuffer();
            new Thread(() -> {
                try {
                    final BufferedReader reader = new BufferedReader(new InputStreamReader(process.getInputStream()));

                    while (true) {
                        final String line = reader.readLine();
                        if (line == null)
                            break;
                        stdOutBuffer.append(line);
                        stdOutBuffer.append('\n');
                        log.info("STDOUT: " + line);
                    }
                } catch (IOException e) {
                    log.warn("Cannot read stdout", e);
                }
            }).start();
            AtomicReference<AdjustDimension> adjustDimension = new AtomicReference<>();
            new Thread(() -> {
                try {
                    final BufferedReader reader = new BufferedReader(new InputStreamReader(process.getErrorStream()));

                    while (true) {
                        final String line = reader.readLine();
                        if (line == null)
                            break;
                        try {
                            final Matcher errorMessageMatcher = HEIGHT_ERROR_PATTERN.matcher(line);
                            if (errorMessageMatcher.find()) {
                                final int width = Integer.parseInt(errorMessageMatcher.group(1));
                                final int height = Integer.parseInt(errorMessageMatcher.group(2));
                                if (height % 2 == 1) {
                                    adjustDimension.set(new AdjustDimension(width, height + 1));
                                }
                            }
                        } catch (Exception e) {
                            log.error("Cannot parse line: {}", line, e);
                        }
                        lastOutput.set(System.nanoTime());
                        if (line.contains(SECOND_PASS_MESSAGE))
                            rewriting.set(true);
                        stdErrBuffer.append(line);
                        stdErrBuffer.append('\n');
                        log.info("STDERR: " + line);
                    }
                } catch (IOException e) {
                    log.warn("Cannot read stdout", e);
                }
            }).start();

            return Mono.fromFuture(process.onExit()).map(p -> {
                final Duration duration = Duration.ofNanos(System.nanoTime() - startTime);
                log.info("Processed in " + duration + ": " + String.join(" ", cmdarray));
                final String stdErr = stdErrBuffer.toString();
                return new ExecuteResult(p.exitValue(), adjustDimension.get(),
                        stdErr.substring(Math.max(0, stdErr.length() - 4000)));
            });

        } catch (IOException e) {
            return Mono.error(e);
        }
    }

    private void watchForStall(final Process process, final String[] cmdarray, final Duration stallTimeout,
            final java.util.concurrent.atomic.AtomicLong lastOutput,
            final java.util.concurrent.atomic.AtomicBoolean rewriting) {
        final Thread watcher = new Thread(() -> {
            try {
                while (process.isAlive()) {
                    Thread.sleep(5000);
                    final Duration silent = Duration.ofNanos(System.nanoTime() - lastOutput.get());
                    if (process.isAlive() && !rewriting.get() && silent.compareTo(stallTimeout) > 0) {
                        final String state = processState(process.pid());
                        final String message = "process " + process.pid() + " wrote nothing for " + silent.toSeconds()
                                + " s, killing it. " + state + " command: " + String.join(" ", cmdarray);
                        log.warn("[hwenc] {}", message);
                        videoEncoding.record(message);
                        process.destroyForcibly();
                        return;
                    }
                }
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        }, "ffmpeg-stall-watch");
        watcher.setDaemon(true);
        watcher.start();
    }

    private static String processState(final long pid) {
        try {
            final String status = java.nio.file.Files.readAllLines(java.nio.file.Path.of("/proc/" + pid + "/status"))
                    .stream().filter(l -> l.startsWith("State") || l.startsWith("Threads"))
                    .collect(Collectors.joining(", "));
            String wchan = "";
            try {
                wchan = " wchan=" + java.nio.file.Files.readString(java.nio.file.Path.of("/proc/" + pid + "/wchan"));
            } catch (IOException | RuntimeException e) {
                // not readable
            }
            return status + wchan;
        } catch (IOException | RuntimeException e) {
            return "state unknown";
        }
    }

    /**
     * ffmpeg says this before it rewrites the finished file to move the index to the front (`-movflags +faststart`).
     */
    static final String SECOND_PASS_MESSAGE = "Starting second pass";

    private record ExecuteResult(int code, AdjustDimension adjustDimension, String stdErrTail) {
    }

    private record AdjustDimension(int width, int height) {
    }
}
