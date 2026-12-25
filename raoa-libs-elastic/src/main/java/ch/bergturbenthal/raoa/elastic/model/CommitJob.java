package ch.bergturbenthal.raoa.elastic.model;

import java.time.Instant;
import java.util.List;
import java.util.UUID;
import lombok.Builder;
import lombok.Value;
import org.springframework.data.annotation.Id;
import org.springframework.data.annotation.PersistenceCreator;
import org.springframework.data.elasticsearch.annotations.Document;
import org.springframework.data.elasticsearch.annotations.Field;
import org.springframework.data.elasticsearch.annotations.FieldType;

@Value
@Builder(toBuilder = true)
@Document(indexName = "commit-job-v1")
public class CommitJob {
    @Id
    UUID commitJobId;

    @Field(type = FieldType.Keyword)
    UUID albumId;

    @Field(type = FieldType.Keyword)
    State currentPhase;

    @Field(type = FieldType.Integer)
    int totalStepCount;

    @Field(type = FieldType.Integer)
    int currentStep;

    @Field(type = FieldType.Object)
    List<ImportFile> files;

    @Field(type = FieldType.Keyword)
    String username;

    @Field(type = FieldType.Keyword)
    String usermail;

    @Field(type = FieldType.Double)
    Instant lastModified;

    public enum State {
        READY, ADD_FILES, WRITE_TREE, DONE, FAILED
    }

    @Value
    public static class ImportFile {
        UUID fileId;
        String filename;
        long size;
        /**
         * The git object id of the file in the album, after the commit read back and checked against its content (null
         * before that, and in jobs of older versions): the client compares it with the file on the device before it
         * deletes that.
         */
        @Field(type = FieldType.Keyword)
        String objectId;

        public ImportFile(final UUID fileId, final String filename, final long size) {
            this(fileId, filename, size, null);
        }

        @PersistenceCreator
        public ImportFile(final UUID fileId, final String filename, final long size, final String objectId) {
            this.fileId = fileId;
            this.filename = filename;
            this.size = size;
            this.objectId = objectId;
        }
    }
}
