package ch.bergturbenthal.raoa.libs.service.impl;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.io.RandomAccessFile;
import java.nio.file.Path;
import java.util.Random;
import org.eclipse.jgit.api.Git;
import org.eclipse.jgit.lib.Constants;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.lib.ObjectInserter;
import org.eclipse.jgit.lib.Repository;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class StoredObjectCheckTest {
    @TempDir
    Path directory;

    @Test
    void anObjectAsItWasWrittenMatches() throws Exception {
        try (Repository repository = Git.init().setBare(true).setDirectory(directory.toFile()).call().getRepository()) {
            final ObjectId id = insert(repository, content(300_000, 1));
            assertTrue(StoredObjectCheck.matches(repository.open(id), id));
        }
    }

    @Test
    void anotherIdDoesNotMatch() throws Exception {
        try (Repository repository = Git.init().setBare(true).setDirectory(directory.toFile()).call().getRepository()) {
            final ObjectId id = insert(repository, content(1000, 2));
            final ObjectId other = insert(repository, content(1000, 3));
            assertFalse(StoredObjectCheck.matches(repository.open(id), other));
        }
    }

    /** A few bytes changed in the stored file, as bad memory did to a pack: the compressed stream breaks. */
    @Test
    void aCorruptStoredObjectIsNoticed() throws Exception {
        try (Repository repository = Git.init().setBare(true).setDirectory(directory.toFile()).call().getRepository()) {
            final ObjectId id = insert(repository, content(300_000, 4));
            final Path loose = directory.resolve("objects").resolve(id.name().substring(0, 2))
                    .resolve(id.name().substring(2));
            loose.toFile().setWritable(true);
            try (RandomAccessFile file = new RandomAccessFile(loose.toFile(), "rw")) {
                file.seek(file.length() / 2);
                file.write(new byte[] { 1, 2, 3, 4, 5, 6, 7, 8 });
            }
            assertThrows(IOException.class, () -> StoredObjectCheck.matches(repository.open(id), id));
        }
    }

    private static ObjectId insert(final Repository repository, final byte[] content) throws IOException {
        try (ObjectInserter inserter = repository.newObjectInserter()) {
            final ObjectId id = inserter.insert(Constants.OBJ_BLOB, content);
            inserter.flush();
            return id;
        }
    }

    private static byte[] content(final int size, final long seed) {
        final byte[] bytes = new byte[size];
        new Random(seed).nextBytes(bytes);
        return bytes;
    }
}
