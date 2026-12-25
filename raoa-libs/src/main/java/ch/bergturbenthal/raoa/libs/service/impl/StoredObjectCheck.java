package ch.bergturbenthal.raoa.libs.service.impl;

import java.io.IOException;
import java.security.MessageDigest;
import org.eclipse.jgit.lib.AnyObjectId;
import org.eclipse.jgit.lib.Constants;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.lib.ObjectLoader;
import org.eclipse.jgit.lib.ObjectStream;

/**
 * Reads an object back from the repository and computes its id from what is stored. JGit computes the id of a new
 * object from the data it gets and does not look at what lands on the disk: a bit that flips on the way (a machine with
 * bad memory wrote a corrupt pack that way) is only noticed when the object is read again, maybe after the original is
 * gone.
 */
public final class StoredObjectCheck {
    private StoredObjectCheck() {
    }

    /**
     * @return true when the stored content has the expected id; false when it differs or is shorter or longer than its
     *         header says
     *
     * @throws IOException
     *             the object cannot be read (a corrupt compressed stream ends here)
     */
    public static boolean matches(final ObjectLoader loader, final AnyObjectId expected) throws IOException {
        final MessageDigest digest = Constants.newMessageDigest();
        final long size = loader.getSize();
        digest.update(Constants.encodedTypeString(loader.getType()));
        digest.update((byte) ' ');
        digest.update(Constants.encodeASCII(size));
        digest.update((byte) 0);
        long read = 0;
        try (ObjectStream stream = loader.openStream()) {
            final byte[] buffer = new byte[64 * 1024];
            int count;
            while ((count = stream.read(buffer)) > 0) {
                digest.update(buffer, 0, count);
                read += count;
            }
        }
        return read == size && ObjectId.fromRaw(digest.digest()).equals(expected);
    }
}
