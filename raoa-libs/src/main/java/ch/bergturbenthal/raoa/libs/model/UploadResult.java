package ch.bergturbenthal.raoa.libs.model;

import java.time.Instant;
import java.util.UUID;
import lombok.Value;

@Value
public class UploadResult {
    UUID fileId;
    long byteCount;
    /** null when no autoadd time fits: the file stays on the server anyway, a corrected autoadd places it */
    UUID suggestedAlbum;
    /**
     * The time of recording by which the album is chosen: the client sorts the files again by it when an autoadd time
     * changes, without uploading them again. Null for a file that the import does not take.
     */
    Instant captureTime;
}
