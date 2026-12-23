package ch.bergturbenthal.raoa.elastic.model;

import java.time.Instant;
import lombok.Builder;
import lombok.Value;
import org.springframework.data.annotation.Id;
import org.springframework.data.elasticsearch.annotations.Document;
import org.springframework.data.elasticsearch.annotations.Field;
import org.springframework.data.elasticsearch.annotations.FieldType;

/** The secret of a pairing code that this instance has handed out, valid once and for a short time. */
@Document(indexName = "pairing_invitation_1", createIndex = true)
@Value
@Builder(toBuilder = true)
public class PairingInvitation {
    /** the SHA-256 of the secret, see {@link Peer#hashToken(String)} */
    @Id
    @Field(type = FieldType.Keyword)
    String id;

    @Field(type = FieldType.Double)
    Instant validUntil;
}
