package ch.bergturbenthal.raoa.processor.media.service.impl;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;
import java.time.ZoneId;
import java.time.format.DateTimeFormatter;
import java.time.format.DateTimeParseException;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.TimeZone;
import java.util.concurrent.TimeUnit;
import lombok.extern.slf4j.Slf4j;
import org.apache.tika.metadata.Metadata;
import org.apache.tika.metadata.Property;
import org.apache.tika.metadata.TIFF;
import org.apache.tika.metadata.TikaCoreProperties;
import org.apache.tika.metadata.XMPDM;

/**
 * What Tika does not find in some video containers (mkv: no size, no duration, no time), asked from ffprobe and, for
 * the recording time of an AVCHD camcorder, from exiftool.
 * <p>
 * An old camcorder (.mts) writes the recording time into the h264 stream (the MDPM data of each picture), where a
 * remuxed mkv still has it, but exiftool reads it only from a transport stream: a few seconds of the video are copied
 * into one and exiftool reads that.
 */
@Slf4j
final class VideoProbe {
    /** The recording time as the camera wrote it: local time without a zone, like the exif time of a photo. */
    private static final DateTimeFormatter LOCAL = DateTimeFormatter.ofPattern("yyyy-MM-dd'T'HH:mm:ss");

    record Info(Optional<Integer> width, Optional<Integer> height, Optional<Duration> duration,
            Optional<Instant> created) {
    }

    private VideoProbe() {
    }

    /** Fills what is missing in the metadata of a video. */
    static void complete(final File file, final Metadata metadata, final TimeZone zone) {
        final boolean noSize = metadata.get(TIFF.IMAGE_WIDTH) == null && metadata.get("Image Width") == null;
        final boolean noDuration = metadata.get(XMPDM.DURATION) == null && metadata.get("Media Duration") == null;
        final boolean noTime = metadata.get(TikaCoreProperties.CREATED) == null
                && metadata.get("Media Create Date") == null;
        final boolean noCamera = metadata.get(TIFF.EQUIPMENT_MAKE) == null && metadata.get("Make") == null;
        // always asked (a tenth of a second): only ffprobe knows whether the video is turned
        final Info info = probe(file);
        if (noSize && info.width().isPresent() && info.height().isPresent()) {
            metadata.set(TIFF.IMAGE_WIDTH, info.width().get());
            metadata.set(TIFF.IMAGE_LENGTH, info.height().get());
        } else if (!noSize)
            markTurned(metadata, info);
        if (noDuration)
            info.duration().ifPresent(d -> metadata.set(XMPDM.DURATION, Double.toString(d.toMillis() / 1000.0)));
        Map<String, String> tags = Map.of();
        if (noTime || noCamera)
            tags = cameraTags(file);
        if (noTime) {
            // the time of the container is UTC; the stored one is read in the zone of the instance like an exif time
            Optional<String> time = info.created().map(instant -> LOCAL.format(instant.atZone(zone.toZoneId())));
            if (time.isEmpty())
                time = Optional.ofNullable(tags.get("DateTimeOriginal")).flatMap(t -> localTime(t, zone.toZoneId()));
            time.ifPresent(t -> metadata.set(TikaCoreProperties.CREATED, t));
        }
        // the camera: only what the file does not have already, under the names that TikaUtil reads
        put(metadata, TIFF.EQUIPMENT_MAKE, tags.get("Make"));
        put(metadata, TIFF.EQUIPMENT_MODEL, tags.get("Model"));
        put(metadata, Property.internalText("Lens Model"), tags.get("LensModel"));
        put(metadata, TIFF.FOCAL_LENGTH, tags.get("FocalLength"));
        final String focal35 = tags.get("FocalLengthIn35mmFormat");
        put(metadata, Property.internalReal("Exif SubIFD:Focal Length 35"), focal35 == null ? null : focal35 + " mm");
        put(metadata, TIFF.F_NUMBER, tags.get("FNumber"));
        put(metadata, TIFF.EXPOSURE_TIME, tags.get("ExposureTime"));
        put(metadata, TIFF.ISO_SPEED_RATINGS, tags.get("ISO"));
        put(metadata, TikaCoreProperties.LATITUDE, tags.get("GPSLatitude"));
        put(metadata, TikaCoreProperties.LONGITUDE, tags.get("GPSLongitude"));
    }

    /**
     * Tika tells the size as stored (an upright phone video: 1920x1080, turned by 90 degrees when shown) and no
     * orientation. When the size as shown is the stored one turned, the orientation of a photo turned by 90 degrees is
     * set (6), so {@code TikaUtil.extractTargetWidth/Height} give the size as shown, for the size of the preview
     * (ffmpeg turns the picture before it scales: with the stored size the preview was squeezed into a lying picture)
     * and for the index (the grid would draw it lying).
     */
    private static void markTurned(final Metadata metadata, final Info shown) {
        if (metadata.get(TIFF.ORIENTATION) != null || shown.width().isEmpty() || shown.height().isEmpty())
            return;
        final Optional<Integer> width = ch.bergturbenthal.raoa.libs.util.TikaUtil.extractWidth(metadata);
        final Optional<Integer> height = ch.bergturbenthal.raoa.libs.util.TikaUtil.extractHeight(metadata);
        if (width.isEmpty() || height.isEmpty() || width.get().equals(height.get()))
            return;
        if (width.equals(shown.height()) && height.equals(shown.width()))
            metadata.set(TIFF.ORIENTATION, "6");
    }

    private static void put(final Metadata metadata, final Property property, final String value) {
        if (value == null || value.isBlank() || metadata.get(property) != null)
            return;
        if (property.isMultiValuePermitted())
            metadata.add(property, value);
        else
            metadata.set(property, value);
    }

    static Info probe(final File file) {
        final String output = run(30, "ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
                "stream=width,height:stream_side_data=rotation:stream_tags=creation_time,rotate:format=duration"
                        + ":format_tags=creation_time",
                "-of", "default=noprint_wrappers=1", file.getAbsolutePath()).orElse("");
        Optional<Integer> width = Optional.empty();
        Optional<Integer> height = Optional.empty();
        Optional<Duration> duration = Optional.empty();
        Optional<Instant> created = Optional.empty();
        int rotation = 0;
        for (final String line : output.split("\n")) {
            final int eq = line.indexOf('=');
            if (eq < 0)
                continue;
            final String key = line.substring(0, eq).trim();
            final String value = line.substring(eq + 1).trim();
            switch (key) {
                case "width" -> width = positive(value);
                case "height" -> height = positive(value);
                case "duration" -> duration = seconds(value);
                case "TAG:creation_time" -> {
                    if (created.isEmpty())
                        created = instant(value);
                }
                // side data of newer files, the tag of older ones; -90 and 270 turn the same way for the size
                case "rotation", "TAG:rotate" -> rotation = positive(value.replace("-", "")).orElse(0);
                default -> {
                }
            }
        }
        // ffprobe tells the size as stored; ffmpeg turns the picture before it scales, and the viewer shows it turned:
        // a phone video held upright is 1920x1080 with a rotation of 90 and has to count as 1080x1920
        if (rotation % 180 == 90)
            return new Info(height, width, duration, created);
        return new Info(width, height, duration, created);
    }

    /** Width and height of the first video stream (empty if it cannot be read). */
    static Optional<int[]> size(final File file) {
        final Info info = probe(file);
        if (info.width().isPresent() && info.height().isPresent())
            return Optional.of(new int[] { info.width().get(), info.height().get() });
        return Optional.empty();
    }

    /** What exiftool asks of the camera (names of the tags, numbers as numbers, the time as `yyyy-MM-ddTHH:mm:ss`). */
    private static final List<String> EXIF_TAGS = List.of("-DateTimeOriginal", "-Make", "-Model", "-LensModel",
            "-FocalLength#", "-FocalLengthIn35mmFormat#", "-FNumber#", "-ExposureTime#", "-ISO#", "-GPSLatitude#",
            "-GPSLongitude#");

    /**
     * What the camera wrote about itself: first what exiftool finds in the file, then, for a time it did not find, in
     * the first seconds of the video stream. An AVCHD camcorder (.mts) writes the recording time and its make into
     * every picture of the h264 stream (the MDPM data), which a remuxed mkv still has, but exiftool reads that only
     * from a transport stream: three seconds of the stream are copied into one.
     */
    static Map<String, String> cameraTags(final File file) {
        final Map<String, String> tags = new HashMap<>(exif(file, false));
        if (tags.containsKey("DateTimeOriginal"))
            return tags;
        Path dir = null;
        try {
            dir = Files.createTempDirectory("raoa-probe");
            final Path ts = dir.resolve("start.ts");
            if (run(60, "ffmpeg", "-v", "error", "-y", "-i", file.getAbsolutePath(), "-t", "3", "-map", "0:v:0", "-c",
                    "copy", "-f", "mpegts", ts.toString()).isPresent() && Files.exists(ts))
                exif(ts.toFile(), true).forEach(tags::putIfAbsent);
        } catch (IOException e) {
            log.warn("Cannot read the camera data of {}", file, e);
        } finally {
            if (dir != null)
                deleteTree(dir);
        }
        return tags;
    }

    /** The tags of exiftool in the form `-Name=value`; of a tag that comes more than once (every picture) the first. */
    private static Map<String, String> exif(final File file, final boolean embedded) {
        final List<String> command = new ArrayList<>(List.of("exiftool", "-args"));
        if (embedded)
            command.add("-ee3");
        command.addAll(EXIF_TAGS);
        command.add(file.getAbsolutePath());
        final Map<String, String> tags = new HashMap<>();
        for (final String line : run(60, command.toArray(new String[0])).orElse("").split("\n")) {
            final int eq = line.indexOf('=');
            if (line.startsWith("-") && eq > 1)
                tags.putIfAbsent(line.substring(1, eq).replace("#", ""), line.substring(eq + 1).trim());
        }
        return tags;
    }

    private static final java.util.regex.Pattern EXIF_TIME = java.util.regex.Pattern
            .compile("(\\d{4}):(\\d{2}):(\\d{2})[ T](\\d{2}):(\\d{2}):(\\d{2})(?:\\.\\d+)?\\s*(Z|[+-]\\d{2}:?\\d{2})?");

    /**
     * A time as exiftool writes it ({@code 2025:06:01 10:00:00}, maybe with fractions and an offset) as the local time
     * of the camera, the way an exif time of a photo is stored. With an offset other than zero the time is turned into
     * the zone of the instance (a phone that writes {@code +02:00} knows where it was). An offset of zero counts as
     * none: an AVCHD camcorder writes {@code +00:00} into its MDPM data whatever zone it was set to (a JVC recorded in
     * Switzerland in May said +00:00), so its time is the local time like before.
     */
    static Optional<String> localTime(final String value, final ZoneId zone) {
        final java.util.regex.Matcher m = EXIF_TIME.matcher(value.trim());
        if (!m.matches())
            return Optional.empty();
        try {
            final java.time.LocalDateTime local = java.time.LocalDateTime.of(Integer.parseInt(m.group(1)),
                    Integer.parseInt(m.group(2)), Integer.parseInt(m.group(3)), Integer.parseInt(m.group(4)),
                    Integer.parseInt(m.group(5)), Integer.parseInt(m.group(6)));
            final String offset = m.group(7);
            if (offset == null || offset.equals("Z"))
                return Optional.of(LOCAL.format(local));
            final java.time.ZoneOffset zoneOffset = java.time.ZoneOffset
                    .of(offset.length() == 5 ? offset.substring(0, 3) + ":" + offset.substring(3) : offset);
            if (zoneOffset.getTotalSeconds() == 0)
                return Optional.of(LOCAL.format(local));
            return Optional.of(LOCAL.format(local.atOffset(zoneOffset).atZoneSameInstant(zone)));
        } catch (java.time.DateTimeException | NumberFormatException e) {
            // 0000:00:00 00:00:00 and the like: no time
            return Optional.empty();
        }
    }

    private static Optional<Integer> positive(final String value) {
        try {
            final int number = Integer.parseInt(value);
            return number > 0 ? Optional.of(number) : Optional.empty();
        } catch (NumberFormatException e) {
            return Optional.empty();
        }
    }

    private static Optional<Duration> seconds(final String value) {
        try {
            final double seconds = Double.parseDouble(value);
            return seconds > 0 ? Optional.of(Duration.ofMillis(Math.round(seconds * 1000))) : Optional.empty();
        } catch (NumberFormatException e) {
            return Optional.empty();
        }
    }

    private static Optional<Instant> instant(final String value) {
        try {
            return Optional.of(Instant.parse(value));
        } catch (DateTimeParseException e) {
            try {
                return Optional.of(
                        java.time.LocalDateTime.parse(value.replace(' ', 'T')).atZone(ZoneId.of("UTC")).toInstant());
            } catch (DateTimeParseException ex) {
                return Optional.empty();
            }
        }
    }

    /**
     * Output of a program (empty if it does not exist, fails or takes longer than the limit). Its error output is
     * discarded, not closed: a program that writes a warning into a closed pipe gets SIGPIPE, which ends exiftool
     * (perl); ffmpeg ignores it. The output is read on a thread of its own, so that a program that hangs without
     * closing it is still ended at the limit.
     */
    static Optional<String> run(final int seconds, final String... command) {
        final Process process;
        try {
            process = new ProcessBuilder(command).redirectError(ProcessBuilder.Redirect.DISCARD).start();
            process.getOutputStream().close();
        } catch (IOException e) {
            log.debug("Cannot run {}: {}", command[0], e.getMessage());
            return Optional.empty();
        }
        final java.util.concurrent.FutureTask<byte[]> output = new java.util.concurrent.FutureTask<>(
                () -> process.getInputStream().readAllBytes());
        Thread.ofVirtual().name("probe-output").start(output);
        try {
            if (!process.waitFor(seconds, TimeUnit.SECONDS)) {
                log.warn("{} took longer than {} s, ended", command[0], seconds);
                process.destroyForcibly();
                return Optional.empty();
            }
            final byte[] bytes = output.get(10, TimeUnit.SECONDS);
            return process.exitValue() == 0 ? Optional.of(new String(bytes, StandardCharsets.UTF_8)) : Optional.empty();
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            process.destroyForcibly();
            return Optional.empty();
        } catch (java.util.concurrent.ExecutionException | java.util.concurrent.TimeoutException e) {
            log.debug("Cannot read the output of {}: {}", command[0], e.getMessage());
            process.destroyForcibly();
            return Optional.empty();
        }
    }

    private static void deleteTree(final Path dir) {
        try (var files = Files.walk(dir)) {
            for (final Path path : (Iterable<Path>) files.sorted(Comparator.reverseOrder())::iterator)
                Files.deleteIfExists(path);
        } catch (IOException e) {
            log.debug("Cannot remove {}", dir, e);
        }
    }
}
