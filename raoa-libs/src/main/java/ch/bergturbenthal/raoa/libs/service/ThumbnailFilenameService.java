package ch.bergturbenthal.raoa.libs.service;

import java.io.File;
import java.util.UUID;
import java.util.stream.Stream;
import lombok.Value;
import org.eclipse.jgit.lib.ObjectId;

public interface ThumbnailFilenameService {
    File findThumbnailOf(UUID album, ObjectId entry, int size);

    File findVideoThumbnailOf(UUID album, ObjectId entry, int size);

    Stream<FileAndScale> listThumbnailsOf(UUID album, ObjectId entry);

    @Value
    class FileAndScale {
        File file;
        File videoFile;
        int size;

        /** The smallest size with a video preview: the client plays videos only in the single view. */
        public static final int MIN_VIDEO_SIZE = 800;

        /** Smaller sizes only have a still image, no video. */
        public boolean hasVideo() {
            return size >= MIN_VIDEO_SIZE;
        }
    }
}
