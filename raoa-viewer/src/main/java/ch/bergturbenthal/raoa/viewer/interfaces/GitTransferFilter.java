package ch.bergturbenthal.raoa.viewer.interfaces;

import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.impl.TransferLease;
import jakarta.annotation.PreDestroy;
import jakarta.servlet.FilterChain;
import jakarta.servlet.ServletException;
import jakarta.servlet.http.HttpServletRequest;
import jakarta.servlet.http.HttpServletResponse;
import lombok.extern.slf4j.Slf4j;
import org.eclipse.jgit.lib.Repository;
import org.jetbrains.annotations.NotNull;
import org.springframework.stereotype.Component;
import org.springframework.web.filter.OncePerRequestFilter;

import java.io.IOException;
import java.nio.file.Path;
import java.time.Duration;
import java.util.UUID;

/**
 * Tells the repack job of the helm chart that a transfer of an album is running ({@link TransferLease}), and refuses
 * the transfer with 503 while the job repacks that album (the client tries again later).
 */
@Slf4j
@Component
public class GitTransferFilter extends OncePerRequestFilter {
    /** Seconds that a client waits before it tries again; a repack of a big album takes a while. */
    private static final String RETRY_AFTER_SECONDS = "300";
    private final AlbumList albumList;
    private final TransferLease lease = new TransferLease();

    public GitTransferFilter(final AlbumList albumList) {
        this.albumList = albumList;
    }

    static UUID albumIdOf(final String pathInfo) {
        if (pathInfo == null)
            return null;
        final String[] parts = pathInfo.split("/");
        // "/<album>/info/refs": the first part is empty
        if (parts.length < 2)
            return null;
        try {
            return UUID.fromString(parts[1]);
        } catch (IllegalArgumentException e) {
            return null;
        }
    }

    @Override
    protected boolean shouldNotFilter(final @NotNull HttpServletRequest request) {
        return !"/git".equals(request.getServletPath());
    }

    @Override
    protected void doFilterInternal(final @NotNull HttpServletRequest request,
            final @NotNull HttpServletResponse response, final @NotNull FilterChain filterChain)
            throws ServletException, IOException {
        final UUID albumId = albumIdOf(request.getPathInfo());
        final Path directory = albumId == null ? null : directoryOf(albumId);
        if (directory == null) {
            filterChain.doFilter(request, response);
            return;
        }
        final TransferLease.Handle handle;
        try {
            handle = lease.acquire(directory);
        } catch (TransferLease.RepackRunningException e) {
            log.info("Transfer of album {} refused: {}", albumId, e.getMessage());
            response.setHeader("Retry-After", RETRY_AFTER_SECONDS);
            response.sendError(HttpServletResponse.SC_SERVICE_UNAVAILABLE,
                    "The repository is being repacked, try again later");
            return;
        }
        try {
            filterChain.doFilter(request, response);
        } finally {
            handle.close();
        }
    }

    private Path directoryOf(final UUID albumId) {
        try {
            final Repository repository = albumList.getAlbum(albumId).flatMap(GitAccess::getRepository)
                    .block(Duration.ofSeconds(10));
            return repository == null || repository.getDirectory() == null ? null : repository.getDirectory().toPath();
        } catch (RuntimeException e) {
            // the resolver answers the request properly (404 or 500)
            log.debug("No directory for album {}", albumId, e);
            return null;
        }
    }

    @PreDestroy
    public void close() {
        lease.close();
    }
}
