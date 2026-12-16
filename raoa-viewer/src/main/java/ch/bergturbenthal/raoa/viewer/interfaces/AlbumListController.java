package ch.bergturbenthal.raoa.viewer.interfaces;

import ch.bergturbenthal.raoa.elastic.model.AlbumData;
import ch.bergturbenthal.raoa.elastic.service.impl.ElasticSearchDataViewService;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.ThumbnailFilenameService;
import ch.bergturbenthal.raoa.viewer.properties.ViewerProperties;
import ch.bergturbenthal.raoa.viewer.service.AuthorizationManager;
import ch.bergturbenthal.raoa.viewer.service.impl.MediaUrlSigner;
import ch.bergturbenthal.raoa.viewer.service.impl.GitBlobRessource;
import io.micrometer.core.instrument.MeterRegistry;
import io.micrometer.core.instrument.Tags;
import jakarta.servlet.http.HttpServletResponse;
import lombok.Cleanup;
import lombok.extern.slf4j.Slf4j;
import org.apache.commons.io.IOUtils;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.treewalk.filter.TreeFilter;
import org.jetbrains.annotations.NotNull;
import org.springframework.core.io.FileSystemResource;
import org.springframework.core.io.Resource;
import org.springframework.http.CacheControl;
import org.springframework.http.ContentDisposition;
import org.springframework.http.HttpEntity;
import org.springframework.http.HttpHeaders;
import org.springframework.http.HttpStatus;
import org.springframework.http.MediaType;
import org.springframework.http.ResponseEntity;
import org.springframework.security.core.context.SecurityContext;
import org.springframework.security.core.context.SecurityContextHolder;
import org.springframework.stereotype.Controller;
import org.springframework.web.bind.annotation.ExceptionHandler;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.ResponseBody;
import reactor.core.publisher.Mono;
import reactor.util.function.Tuple2;
import reactor.util.function.Tuples;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.PrintWriter;
import java.time.Duration;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Supplier;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

@Slf4j
@Controller
@RequestMapping("rest")
public class AlbumListController {
    public static final TreeFilter IMAGE_FILE_FILTER = ElasticSearchDataViewService.IMAGE_FILE_FILTER;
    public static final ResponseEntity<Resource> NOT_FOUND_RESPONSE = new ResponseEntity<>(HttpStatus.NOT_FOUND);
    private static final ResponseEntity<Resource> UNAUTHORIZED_RESPONSE = new ResponseEntity<>(HttpStatus.UNAUTHORIZED);
    private static final ResponseEntity<Resource> FORBIDDEN_RESPONSE = new ResponseEntity<>(HttpStatus.FORBIDDEN);
    /** kind of media link, part of the signature */
    public static final String VIDEO_LINK_KIND = "videothumbnail";
    public static final String IMAGE_LINK_KIND = "thumbnail";
    public static final MediaType NEF = MediaType.parseMediaType("image/x-nikon-nef");
    public static final MediaType VIDEO_THUMBNAIL_TYPE = MediaType.valueOf("video/mp4");
    private static final MediaType TIFF = MediaType.parseMediaType("image/tiff");
    private final AlbumList albumList;
    private final ViewerProperties viewerProperties;
    private final ThumbnailFilenameService thumbnailFilenameService;
    private final AuthorizationManager authorizationManager;
    private final MeterRegistry meterRegistry;
    private final MediaUrlSigner mediaUrlSigner;
    private final AtomicInteger failCount = new AtomicInteger();

    public AlbumListController(final AlbumList albumList, final ViewerProperties viewerProperties,
            final ThumbnailFilenameService thumbnailFilenameService, final AuthorizationManager authorizationManager,
            final MediaUrlSigner mediaUrlSigner, MeterRegistry meterRegistry) {
        this.albumList = albumList;
        this.viewerProperties = viewerProperties;
        this.thumbnailFilenameService = thumbnailFilenameService;
        this.authorizationManager = authorizationManager;
        this.mediaUrlSigner = mediaUrlSigner;
        this.meterRegistry = meterRegistry;

        meterRegistry.gauge("limiter2.failed", failCount, AtomicInteger::get);
    }

    // invalid object ids (InvalidObjectIdException) are client errors, not server errors
    @ExceptionHandler(IllegalArgumentException.class)
    public ResponseEntity<Void> handleInvalidArgument(final IllegalArgumentException ex) {
        return ResponseEntity.badRequest().build();
    }

    @NotNull
    private static MediaType fixContentType(final MediaType mediaType, final String filename) {
        if (mediaType.equals(TIFF) && filename.toLowerCase().endsWith(".nef")) {
            return NEF;
        }
        return mediaType;
    }

    /**
     * A device without a login (a Chromecast) uses a link signed by {@link MediaUrlSigner} (<code>exp</code> and
     * <code>sig</code>). Without a signature the normal login is required.
     */
    @GetMapping("album/{albumId}/{imageId}/thumbnail")
    public @ResponseBody Mono<ResponseEntity<Resource>> takeThumbnail(@PathVariable("albumId") UUID albumId,
            @PathVariable("imageId") String fileId,
            @RequestParam(name = "maxLength", defaultValue = "1600") int maxLength,
            @RequestParam(name = "exp", required = false) Long expiry,
            @RequestParam(name = "sig", required = false) String signature) {
        final ObjectId objectId = ObjectId.fromString(fileId);
        if (signature != null || expiry != null) {
            if (expiry == null
                    || !mediaUrlSigner.verify(albumId, fileId, IMAGE_LINK_KIND, maxLength, expiry, signature))
                return Mono.just(FORBIDDEN_RESPONSE);
            return Mono.just(thumbnailResponse(albumId, fileId, objectId, maxLength));
        }
        return checkAccessAndReturn(albumId, () -> thumbnailResponse(albumId, fileId, objectId, maxLength));
    }

    private ResponseEntity<Resource> thumbnailResponse(final UUID albumId, final String fileId, final ObjectId objectId,
            final int maxLength) {
        final File thumbnailFile = thumbnailFilenameService.findThumbnailOf(albumId, objectId, maxLength);
        if (!thumbnailFile.exists())
            return NOT_FOUND_RESPONSE;
        Resource res = new FileSystemResource(thumbnailFile);
        final HttpHeaders headers = new HttpHeaders();
        headers.setContentType(MediaType.IMAGE_JPEG);
        headers.setCacheControl(CacheControl.maxAge(1, TimeUnit.DAYS));
        headers.setETag("\"" + fileId + ".tmb\"");
        return new ResponseEntity<>(res, headers, HttpStatus.OK);
    }

    @NotNull
    private Mono<ResponseEntity<Resource>> checkAccessAndReturn(final UUID albumId,
            final Supplier<ResponseEntity<Resource>> entitySupplier) {
        return authorizationManager.currentUser(SecurityContextHolder.getContext()).flatMap(user -> {
            final String email = user.getUserData().getEmail();
            final long startTime = System.nanoTime();
            return authorizationManager.canUserAccessToAlbum(albumId, Mono.just(user)).map(allowed -> {
                if (!allowed) {
                    return FORBIDDEN_RESPONSE;
                }
                return entitySupplier.get();
            }).defaultIfEmpty(NOT_FOUND_RESPONSE).doOnNext(response -> {
                final Tags tags = Tags.of("result", String.valueOf(response.getStatusCode().value()), "user", email);
                meterRegistry.timer("raoa.download.thumbnail", tags)
                        .record(Duration.ofNanos(System.nanoTime() - startTime));
                try {
                    final Resource body = response.getBody();
                    if (body != null)
                        meterRegistry.counter("raoa.download.thumbnail.bytes", tags).increment(body.contentLength());
                } catch (IOException ex) {
                    log.warn("Cannot determine resource size", ex);
                }
            });
        }).defaultIfEmpty(UNAUTHORIZED_RESPONSE);
    }

    /**
     * A video tag cannot send an authorization header. It uses a link signed by {@link MediaUrlSigner}
     * (<code>exp</code> and <code>sig</code>), which any instance can verify. Without a signature the normal login is
     * required.
     */
    @GetMapping("album/{albumId}/{imageId}/videothumbnail")
    public @ResponseBody Mono<ResponseEntity<Resource>> takeVideoThumbnail(@PathVariable("albumId") UUID albumId,
            @PathVariable("imageId") String fileId,
            @RequestParam(name = "maxLength", defaultValue = "1600") int maxLength,
            @RequestParam(name = "exp", required = false) Long expiry,
            @RequestParam(name = "sig", required = false) String signature) {
        final ObjectId objectId = ObjectId.fromString(fileId);
        if (signature != null || expiry != null) {
            if (expiry == null
                    || !mediaUrlSigner.verify(albumId, fileId, VIDEO_LINK_KIND, maxLength, expiry, signature))
                return Mono.just(FORBIDDEN_RESPONSE);
            return Mono.just(videoThumbnailResponse(albumId, fileId, objectId, maxLength));
        }
        return checkAccessAndReturn(albumId, () -> videoThumbnailResponse(albumId, fileId, objectId, maxLength));
    }

    private ResponseEntity<Resource> videoThumbnailResponse(final UUID albumId, final String fileId,
            final ObjectId objectId, final int maxLength) {
        final File thumbnailFile = thumbnailFilenameService.findVideoThumbnailOf(albumId, objectId, maxLength);
        if (!thumbnailFile.exists())
            return NOT_FOUND_RESPONSE;
        Resource res = new FileSystemResource(thumbnailFile);
        final HttpHeaders headers = new HttpHeaders();
        headers.setContentType(VIDEO_THUMBNAIL_TYPE);
        headers.setCacheControl(CacheControl.maxAge(1, TimeUnit.DAYS));
        headers.setETag("\"" + fileId + ".vid\"");
        // headers.setContentDisposition(
        // ContentDisposition.builder("attachment").filename(t.getT1()).build());
        return new ResponseEntity<>(res, headers, HttpStatus.OK);
    }

    @NotNull
    private ResponseEntity<Resource> createVideoResponse(final UUID albumId, final String fileId, final int maxLength,
            final ObjectId objectId) {
        final File thumbnailFile = thumbnailFilenameService.findVideoThumbnailOf(albumId, objectId, maxLength);
        Resource res = new FileSystemResource(thumbnailFile);
        final HttpHeaders headers = new HttpHeaders();
        headers.setContentType(VIDEO_THUMBNAIL_TYPE);
        headers.setCacheControl(CacheControl.maxAge(1, TimeUnit.DAYS));
        headers.setETag("\"" + fileId + "\"");
        // headers.setContentDisposition(
        // ContentDisposition.builder("attachment").filename(t.getT1()).build());
        return new ResponseEntity<>(res, headers, HttpStatus.OK);
    }

    @GetMapping("album/{albumId}/{imageId}/original")
    public @ResponseBody Mono<ResponseEntity<Resource>> takeOriginal(@PathVariable("albumId") UUID albumId,
            @PathVariable("imageId") String fileId) {

        final Mono<GitAccess> access = albumList.getAlbum(albumId).cache();
        final ObjectId entryId = ObjectId.fromString(fileId);

        return authorizationManager.currentUser(SecurityContextHolder.getContext()).flatMap(user -> {
            final String email = user.getUserData().getEmail();
            final long startTime = System.nanoTime();
            return authorizationManager.canUserAccessToAlbum(albumId, Mono.just(user)).flatMap(allowed -> {
                if (!allowed)
                    return Mono.just(FORBIDDEN_RESPONSE);
                return Mono.zip(
                        access.flatMap(gitAccess -> gitAccess.entryMetdata(entryId))
                                .map(m -> Optional.ofNullable(m.get(org.apache.tika.metadata.HttpHeaders.CONTENT_TYPE))
                                        .map(MediaType::parseMediaType).orElse(MediaType.APPLICATION_OCTET_STREAM)),
                        access.flatMap(gitAccess -> gitAccess.readObject(entryId)),
                        access.flatMap(a -> a.filenameOfObject(entryId))).map(t -> {
                            MediaType mediaType = fixContentType(t.getT1(), t.getT3());
                            final Resource resource = new GitBlobRessource(t.getT2(), mediaType, entryId);
                            final HttpHeaders headers = new HttpHeaders();
                            headers.setContentType(mediaType);
                            headers.setCacheControl(CacheControl.maxAge(1, TimeUnit.DAYS));
                            headers.setETag("\"" + entryId.name() + "\"");
                            return new ResponseEntity<>(resource, headers, HttpStatus.OK);
                        }).defaultIfEmpty(NOT_FOUND_RESPONSE);
            }).doOnNext(response -> {
                if (!response.getStatusCode().is2xxSuccessful())
                    return;
                final Tags tags = Tags.of("user", email);
                meterRegistry.timer("raoa.download.original", tags)
                        .record(Duration.ofNanos(System.nanoTime() - startTime));
                try {
                    final Resource body = response.getBody();
                    if (body != null)
                        meterRegistry.counter("raoa.download.original.bytes", tags).increment(body.contentLength());
                } catch (IOException ex) {
                    log.warn("Cannot determine resource size", ex);
                }
            });
        }).defaultIfEmpty(UNAUTHORIZED_RESPONSE);
    }

    @GetMapping("album-zip/{albumId}")
    public void generateZip(@PathVariable("albumId") UUID album, HttpServletResponse response) throws IOException {
        final SecurityContext securityContext = SecurityContextHolder.getContext();
        if (authorizationManager.currentUser(securityContext).blockOptional().isEmpty()) {
            response.sendError(HttpStatus.UNAUTHORIZED.value());
            return;
        }
        if (!Boolean.TRUE.equals(authorizationManager.canUserAccessToAlbum(securityContext, album).block())) {
            response.sendError(HttpStatus.FORBIDDEN.value());
            return;
        }
        final Mono<GitAccess> gitAccess = albumList.getAlbum(album).cache();
        final Optional<String> optionalFilename = gitAccess.flatMap(GitAccess::getName).map(n -> n + ".zip")
                .blockOptional();
        if (optionalFilename.isEmpty()) {
            response.sendError(HttpStatus.NOT_FOUND.value());
            return;
        }

        final HttpHeaders headers = new HttpHeaders();
        headers.setContentType(MediaType.parseMediaType("application/zip"));
        headers.setContentDisposition(
                ContentDisposition.builder("attachment").filename(optionalFilename.get()).build());

        headers.forEach((header, values) -> {
            values.forEach(v -> response.setHeader(header, v));
        });

        @Cleanup
        final ZipOutputStream zipOutputStream = new ZipOutputStream(response.getOutputStream());
        // zipOutputStream.setMethod(ZipOutputStream.STORED);
        for (Tuple2<GitAccess.GitFileEntry, File> fileData : gitAccess.flatMapMany(g -> g.listFiles(IMAGE_FILE_FILTER))
                .map(entry -> Tuples.of(entry,
                        thumbnailFilenameService.findThumbnailOf(album, entry.getFileId(), 1600)))
                .filter(e -> e.getT2().exists()).toIterable()) {
            zipOutputStream.putNextEntry(new ZipEntry(fileData.getT1().getNameString()));
            @Cleanup
            final FileInputStream fileInputStream = new FileInputStream(fileData.getT2());
            IOUtils.copy(fileInputStream, zipOutputStream);
        }
    }

    @GetMapping("albums")
    public void albums(HttpServletResponse response) throws IOException {
        response.setContentType("text/plain; charset=utf-8");
        final PrintWriter writer = response.getWriter();
        final SecurityContext securityContext = SecurityContextHolder.getContext();

        for (final Tuple2<UUID, String> album : authorizationManager.findVisibleAlbums(securityContext)
                .map(AlbumData::getRepositoryId).flatMap(id -> albumList.getAlbum(id)
                        .flatMapMany(GitAccess::getFullPath).map(path -> Tuples.of(id, path)))
                .toIterable()) {
            writer.println(album.getT1() + ":" + album.getT2());
        }
    }
}
