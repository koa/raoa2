package ch.bergturbenthal.raoa.viewer.model.graphql;

import java.time.Instant;
import java.time.OffsetDateTime;
import java.time.ZoneOffset;
import lombok.Value;

@Value
public class GroupMembershipReference {
    Instant from;
    Instant until;
    GroupReference group;

    // the GraphQL scalar DateTime does not serialize an Instant
    public OffsetDateTime getFrom() {
        return from == null ? null : from.atOffset(ZoneOffset.UTC);
    }

    public OffsetDateTime getUntil() {
        return until == null ? null : until.atOffset(ZoneOffset.UTC);
    }
}
