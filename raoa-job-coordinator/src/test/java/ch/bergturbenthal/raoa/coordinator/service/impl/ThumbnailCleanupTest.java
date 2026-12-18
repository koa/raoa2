package ch.bergturbenthal.raoa.coordinator.service.impl;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Instant;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

class ThumbnailCleanupTest {
    private static final String VALID = "ab" + "c".repeat(38);
    private static final String GONE = "cd" + "e".repeat(38);
    private static final Instant FUTURE = Instant.now().plusSeconds(3600);
    private static final Instant PAST = Instant.now().minusSeconds(3600);

    @TempDir
    Path dir;

    private File create(final String relative, final int length) throws IOException {
        final Path file = dir.resolve(relative);
        Files.createDirectories(file.getParent());
        Files.write(file, new byte[length]);
        return file.toFile();
    }

    @Test
    void keepsPreviewsOfValidFilesAndDeletesTheOthers() throws IOException {
        final File keepJpg = create("800/ab/" + "c".repeat(38) + ".jpg", 10);
        final File keepMp4 = create("1600/ab/" + "c".repeat(38) + ".mp4", 10);
        final File goneJpg = create("800/cd/" + "e".repeat(38) + ".jpg", 100);
        final File smallVideo = create("100/ab/" + "c".repeat(38) + ".mp4", 1000);
        final File tmp = create("800/ab/" + "c".repeat(38) + ".jpg-tmp.jpg", 5);
        final File unknownSize = create("640/ab/" + "c".repeat(38) + ".jpg", 7);

        final ThumbnailCleanup.Result result = ThumbnailCleanup.cleanAlbumDirectory(dir.toFile(), Set.of(VALID), FUTURE,
                false);

        assertEquals(4, result.getFiles());
        assertEquals(100 + 1000 + 5 + 7, result.getBytes());
        assertTrue(keepJpg.exists());
        assertTrue(keepMp4.exists());
        assertFalse(goneJpg.exists());
        assertFalse(smallVideo.exists());
        assertFalse(tmp.exists());
        assertFalse(unknownSize.exists());
        assertFalse(new File(dir.toFile(), "cd").exists(), "emptied directories are removed");
    }

    @Test
    void dryRunOnlyCounts() throws IOException {
        final File gone = create("800/cd/" + "e".repeat(38) + ".jpg", 100);

        final ThumbnailCleanup.Result result = ThumbnailCleanup.cleanAlbumDirectory(dir.toFile(), Set.of(VALID), FUTURE,
                true);

        assertEquals(1, result.getFiles());
        assertEquals(100, result.getBytes());
        assertTrue(gone.exists());
    }

    @Test
    void youngFilesStay() throws IOException {
        final File gone = create("800/cd/" + "e".repeat(38) + ".jpg", 100);

        final ThumbnailCleanup.Result result = ThumbnailCleanup.cleanAlbumDirectory(dir.toFile(), Set.of(VALID), PAST,
                false);

        assertEquals(0, result.getFiles());
        assertTrue(gone.exists());
    }

    @Test
    void albumWithoutValidFilesLosesEverythingOldAndIsRemoved() throws IOException {
        create("800/ab/" + "c".repeat(38) + ".jpg", 10);
        final File albumDir = dir.resolve("album").toFile();
        Files.move(dir.resolve("800"), albumDir.toPath().resolveSibling("album-800"));
        create("album/800/ab/" + "c".repeat(38) + ".jpg", 10);

        final ThumbnailCleanup.Result result = ThumbnailCleanup.cleanAlbumDirectory(albumDir, Set.of(), FUTURE, false);

        assertEquals(1, result.getFiles());
        assertFalse(albumDir.exists());
    }
}
