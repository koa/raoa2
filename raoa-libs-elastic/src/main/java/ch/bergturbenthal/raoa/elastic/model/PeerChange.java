package ch.bergturbenthal.raoa.elastic.model;

import java.time.Instant;
import java.util.UUID;
import lombok.Builder;
import lombok.Value;
import org.springframework.data.annotation.Id;
import org.springframework.data.elasticsearch.annotations.Document;
import org.springframework.data.elasticsearch.annotations.Field;
import org.springframework.data.elasticsearch.annotations.FieldType;

/**
 * A paired instance told this one that it has news ("album X has a new state"). The viewer that takes the call writes
 * it, the coordinator reads it and starts a run with that pairing. One document per pairing (same id as the peer): a
 * second call before the first was handled only moves {@code time}, and the coordinator deletes the document only when
 * it is still the one that it read.
 */
@Document(indexName = "peer_change_1", createIndex = true)
@Value
@Builder(toBuilder = true)
public class PeerChange {
    /** the id of the pairing here (the login that called) */
    @Id
    UUID peerId;
    /** the last call */
    @Field(type = FieldType.Double)
    Instant time;
    /** how many albums the last call named (for the log, the run looks at all albums) */
    @Field(type = FieldType.Integer)
    int albums;
}
