package ch.bergturbenthal.raoa.coordinator.service.impl.repack;

import ch.bergturbenthal.raoa.libs.service.impl.StoredObjectCheck;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.Arrays;
import java.util.Comparator;
import java.util.stream.Stream;
import org.eclipse.jgit.internal.storage.file.PackIndex;
import org.eclipse.jgit.lib.Constants;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.lib.ObjectReader;
import org.eclipse.jgit.lib.Repository;
import org.eclipse.jgit.storage.file.FileRepositoryBuilder;

/**
 * Reads a pack that was just written back from the disk and checks every object against its id, before the packs it
 * replaces are deleted. JGit (and git) compute the checksums of a pack from the data they write: a bit that flips after
 * that (a machine with bad memory wrote packs with one wrong bit, btrfs saw nothing) stays unnoticed until the object
 * is read, maybe after the last good copy is gone.
 */
final class PackVerifier {
    /** Directory in the repository where the pack is looked at alone (removed afterwards, and by the next run). */
    static final String VERIFY_DIR = "raoa-verify";

    private PackVerifier() {
    }

    /** A pack whose content is not what its index promises. */
    static class CorruptPackException extends IOException {
        CorruptPackException(final String message) {
            super(message);
        }

        CorruptPackException(final String message, final Throwable cause) {
            super(message, cause);
        }
    }

    /**
     * @param repository
     *            the bare repository (the pack is looked at in a directory of its own there: the repository itself
     *            holds the same objects in its other packs, JGit would read them from there)
     * @param pack
     *            {@code pack-<name>.pack}; the index is next to it ({@code .idx}), a bitmap index is checked if present
     *
     * @return the number of checked objects
     */
    static long verify(final Path repository, final Path pack) throws IOException {
        final String base = pack.getFileName().toString().replaceFirst("\\.pack$", "");
        final Path index = pack.resolveSibling(base + ".idx");
        checkTrailer(index);
        final Path bitmap = pack.resolveSibling(base + ".bitmap");
        if (Files.exists(bitmap))
            checkTrailer(bitmap);

        final Path verifyDir = repository.resolve(VERIFY_DIR);
        deleteTree(verifyDir);
        final Path packDir = verifyDir.resolve("objects").resolve("pack");
        Files.createDirectories(packDir);
        try {
            link(pack, packDir.resolve(base + ".pack"));
            link(index, packDir.resolve(base + ".idx"));
            final PackIndex packIndex = PackIndex.open(index.toFile());
            long checked = 0;
            try (Repository alone = new FileRepositoryBuilder().setGitDir(verifyDir.toFile())
                    .setObjectDirectory(verifyDir.resolve("objects").toFile()).setBare().build();
                    ObjectReader reader = alone.newObjectReader()) {
                for (final PackIndex.MutableEntry entry : packIndex) {
                    final ObjectId id = entry.toObjectId();
                    final boolean matches;
                    try {
                        matches = StoredObjectCheck.matches(reader.open(id), id);
                    } catch (IOException | RuntimeException ex) {
                        throw new CorruptPackException(
                                pack.getFileName() + ": object " + id.name() + " is not readable: " + ex, ex);
                    }
                    if (!matches)
                        throw new CorruptPackException(
                                pack.getFileName() + ": object " + id.name() + " has another content than its id");
                    checked++;
                }
            }
            if (checked != packIndex.getObjectCount())
                throw new CorruptPackException(
                        pack.getFileName() + ": checked " + checked + " of " + packIndex.getObjectCount() + " objects");
            return checked;
        } finally {
            deleteTree(verifyDir);
        }
    }

    /** The last 20 bytes of an index and of a bitmap index are the SHA-1 of everything before them. */
    static void checkTrailer(final Path file) throws IOException {
        final long size = Files.size(file);
        if (size < 20)
            throw new CorruptPackException(file.getFileName() + " is too short");
        final MessageDigest digest = Constants.newMessageDigest();
        final byte[] trailer = new byte[20];
        try (InputStream in = Files.newInputStream(file)) {
            final byte[] buffer = new byte[64 * 1024];
            long left = size - 20;
            while (left > 0) {
                final int count = in.read(buffer, 0, (int) Math.min(buffer.length, left));
                if (count < 0)
                    throw new CorruptPackException(file.getFileName() + " ends early");
                digest.update(buffer, 0, count);
                left -= count;
            }
            if (in.readNBytes(trailer, 0, 20) != 20)
                throw new CorruptPackException(file.getFileName() + " ends early");
        }
        if (!Arrays.equals(digest.digest(), trailer))
            throw new CorruptPackException(file.getFileName() + ": checksum does not match its content");
    }

    private static void link(final Path existing, final Path link) throws IOException {
        try {
            Files.createLink(link, existing);
        } catch (UnsupportedOperationException | IOException ex) {
            // a file system without hard links: a symbolic link reads the same file
            Files.createSymbolicLink(link, existing.toAbsolutePath());
        }
    }

    static void deleteTree(final Path dir) throws IOException {
        if (!Files.exists(dir))
            return;
        try (Stream<Path> files = Files.walk(dir)) {
            for (final Path file : files.sorted(Comparator.reverseOrder()).toList())
                Files.deleteIfExists(file);
        }
    }
}
