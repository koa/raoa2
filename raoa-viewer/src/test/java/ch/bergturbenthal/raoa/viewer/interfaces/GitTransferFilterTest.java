package ch.bergturbenthal.raoa.viewer.interfaces;

import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.libs.service.impl.TransferLease;
import org.eclipse.jgit.api.Git;
import org.eclipse.jgit.lib.Repository;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import org.mockito.Mockito;
import org.springframework.mock.web.MockFilterChain;
import org.springframework.mock.web.MockHttpServletRequest;
import org.springframework.mock.web.MockHttpServletResponse;
import reactor.core.publisher.Mono;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicReference;
import java.util.stream.Stream;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

class GitTransferFilterTest {
    @TempDir
    Path directory;

    private final UUID albumId = UUID.randomUUID();
    private Repository repository;
    private GitTransferFilter filter;

    @BeforeEach
    void setUp() throws Exception {
        repository = Git.init().setBare(true).setDirectory(directory.toFile()).call().getRepository();
        final GitAccess access = Mockito.mock(GitAccess.class);
        Mockito.when(access.getRepository()).thenReturn(Mono.just(repository));
        final AlbumList albumList = Mockito.mock(AlbumList.class);
        Mockito.when(albumList.getAlbum(albumId)).thenReturn(Mono.just(access));
        filter = new GitTransferFilter(albumList);
    }

    @AfterEach
    void tearDown() {
        filter.close();
        repository.close();
    }

    private MockHttpServletRequest request(final String pathInfo) {
        final MockHttpServletRequest request = new MockHttpServletRequest("GET", "/git" + pathInfo);
        request.setServletPath("/git");
        request.setPathInfo(pathInfo);
        return request;
    }

    private long leases() throws IOException {
        try (Stream<Path> files = Files.list(directory)) {
            return files.filter(f -> f.getFileName().toString().startsWith(TransferLease.LEASE_PREFIX)).count();
        }
    }

    @Test
    void findsTheAlbumInThePath() {
        assertEquals(albumId, GitTransferFilter.albumIdOf("/" + albumId + "/info/refs"));
        assertNull(GitTransferFilter.albumIdOf("/not-an-album/info/refs"));
        assertNull(GitTransferFilter.albumIdOf(null));
    }

    @Test
    void holdsALeaseWhileTheRequestRuns() throws Exception {
        final AtomicReference<Long> during = new AtomicReference<>();
        final MockFilterChain chain = new MockFilterChain() {
            @Override
            public void doFilter(final jakarta.servlet.ServletRequest request,
                    final jakarta.servlet.ServletResponse response)
                    throws IOException, jakarta.servlet.ServletException {
                during.set(leases());
                super.doFilter(request, response);
            }
        };
        final MockHttpServletResponse response = new MockHttpServletResponse();
        filter.doFilter(request("/" + albumId + "/info/refs"), response, chain);
        assertEquals(1L, during.get());
        assertEquals(200, response.getStatus());
    }

    @Test
    void answers503WhileTheRepositoryIsRepacked() throws Exception {
        Files.writeString(directory.resolve(TransferLease.REPACK_LOCK), "");
        final MockFilterChain chain = new MockFilterChain();
        final MockHttpServletResponse response = new MockHttpServletResponse();
        filter.doFilter(request("/" + albumId + "/info/refs"), response, chain);
        assertEquals(503, response.getStatus());
        assertNotNull(response.getHeader("Retry-After"));
        assertNull(chain.getRequest(), "the request must not reach the git servlet");
    }

    @Test
    void leavesOtherPathsAlone() throws Exception {
        final MockHttpServletRequest request = new MockHttpServletRequest("GET", "/graphql");
        request.setServletPath("/graphql");
        final MockFilterChain chain = new MockFilterChain();
        filter.doFilter(request, new MockHttpServletResponse(), chain);
        assertTrue(chain.getRequest() != null);
        assertEquals(0L, leases());
    }
}
