package ch.bergturbenthal.raoa.viewer.interfaces;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import org.springframework.core.io.FileSystemResource;
import org.springframework.core.io.Resource;

class NextClientResolverTest {
    @TempDir
    Path dir;

    private final NextClientResolver resolver = new NextClientResolver();
    private Resource location;

    @BeforeEach
    void setUp() throws IOException {
        Files.writeString(dir.resolve("index.html"), "index");
        Files.writeString(dir.resolve("app.wasm"), "wasm");
        Files.createDirectories(dir.resolve("img"));
        Files.writeString(dir.resolve("img/icon.png"), "png");
        location = new FileSystemResource(dir.toFile().getPath() + "/");
    }

    private String name(final String path) throws IOException {
        final Resource found = resolver.getResource(path, location);
        return found == null ? null : found.getFilename();
    }

    @Test
    void servesFilesAsTheyAre() throws IOException {
        assertEquals("app.wasm", name("app.wasm"));
        assertEquals("icon.png", name("img/icon.png"));
    }

    @Test
    void theRootIsTheIndex() throws IOException {
        assertEquals("index.html", name(""));
        assertEquals("index.html", name("/"));
    }

    @Test
    void addressesOfTheClientGetTheIndex() throws IOException {
        assertEquals("index.html", name("albums"));
        assertEquals("index.html", name("albums/4711/entry/e1"));
        assertEquals("index.html", name("auth/callback/google"));
    }

    @Test
    void aMissingFileStaysMissing() throws IOException {
        assertNull(name("missing.wasm"));
        assertNull(name("img/missing.png"));
    }

    @Test
    void withoutIndexNothingIsServed() throws IOException {
        Files.delete(dir.resolve("index.html"));
        assertNull(name("albums"));
    }
}
