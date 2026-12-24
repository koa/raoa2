package ch.bergturbenthal.raoa.elastic.model;

import java.time.Instant;
import java.util.List;
import java.util.UUID;
import lombok.Builder;
import lombok.Value;
import org.springframework.data.annotation.Id;
import org.springframework.data.elasticsearch.annotations.Document;
import org.springframework.data.elasticsearch.annotations.Field;
import org.springframework.data.elasticsearch.annotations.FieldType;

/**
 * How the last synchronization with a {@link Peer} went. The coordinator writes it, the viewer shows it. It is a
 * document of its own (same id as the peer), so that the coordinator writing it and the viewer saving the settings of
 * the peer never overwrite each other.
 */
@Document(indexName = "peer_sync_state_1", createIndex = true)
@Value
@Builder(toBuilder = true)
public class PeerSyncState {
    /** Why a run could not even start. */
    public enum Problem {
        /** the other instance gave no answer */
        UNREACHABLE,
        /** the other instance refused the login (disconnected there?) */
        REJECTED,
        /** the key for the stored token is missing or wrong */
        NOT_CONFIGURED,
        /** anything else (details in the log) */
        ERROR
    }

    /** An album that both instances changed: nothing is merged, the album waits until somebody has done it. */
    @Value
    @Builder
    public static class Conflict {
        @Field(type = FieldType.Keyword)
        UUID albumId;
        @Field(type = FieldType.Keyword)
        String path;
        /** the commit of this instance */
        @Field(type = FieldType.Keyword)
        String localHead;
        /** the commit of the other instance */
        @Field(type = FieldType.Keyword)
        String remoteHead;
    }

    /** An album that could not be fetched in the last run (it is tried again in the next one). */
    @Value
    @Builder
    public static class Failure {
        @Field(type = FieldType.Keyword)
        UUID albumId;
        @Field(type = FieldType.Keyword)
        String path;
        @Field(type = FieldType.Keyword)
        String message;
    }

    /** how often a running run writes its sign of life ({@link #runningSeen}) */
    public static final long ALIVE_INTERVAL_SECONDS = 30;
    /** a run without a sign of life for this long has died with its coordinator */
    public static final java.time.Duration DEAD_AFTER = java.time.Duration.ofMinutes(3);

    /** same as {@link Peer#getId()} */
    @Id
    @Field(type = FieldType.Keyword)
    UUID peerId;

    @Field(type = FieldType.Double)
    Instant lastRun;

    /** the last run that did not meet a {@link #problem} and had no failed album */
    @Field(type = FieldType.Double)
    Instant lastSuccess;

    @Field(type = FieldType.Keyword)
    Problem problem;

    /** albums with the same commit on both sides */
    @Field(type = FieldType.Integer)
    int inSync;

    /** albums that were fetched (new or brought up to date) in the last run */
    @Field(type = FieldType.Integer)
    int updated;

    /** albums that are further on here than there (the other instance has to fetch them) */
    @Field(type = FieldType.Integer)
    int ahead;

    /** albums of the other instance that are not taken because of the selection */
    @Field(type = FieldType.Integer)
    int notSelected;

    /**
     * albums that need a transfer while they are being repacked, by the other instance (it said so itself) or here (the
     * lock of the repack job); tried again at the next run. A wrapper: a document of an earlier version has no such
     * field.
     */
    @Field(type = FieldType.Integer)
    Integer repacking;

    @Field(type = FieldType.Object)
    List<Conflict> conflicts;

    @Field(type = FieldType.Object)
    List<Failure> failures;

    /**
     * Set while a run is going on: when it started (null = no run). The coordinator writes it at the start, refreshes
     * {@link #runningSeen} while the run lasts and removes all four with the result. A run whose coordinator died
     * leaves them behind: {@link #runningSeen} then stops moving.
     */
    @Field(type = FieldType.Double)
    Instant runningSince;

    /** the last sign of life of the run in {@link #runningSince} */
    @Field(type = FieldType.Double)
    Instant runningSeen;

    /** albums the run is finished with */
    @Field(type = FieldType.Integer)
    Integer runningDone;

    /** albums the run looks at (null while it still asks the other instance for its albums) */
    @Field(type = FieldType.Integer)
    Integer runningTotal;

    /** @return true if a run is going on and gave a sign of life lately */
    public boolean isAlive(final Instant now) {
        return runningSince != null && runningSeen != null && runningSeen.plus(DEAD_AFTER).isAfter(now);
    }

    /** The same without the fields of a running run. */
    public PeerSyncState finished() {
        return toBuilder().runningSince(null).runningSeen(null).runningDone(null).runningTotal(null).build();
    }
}
