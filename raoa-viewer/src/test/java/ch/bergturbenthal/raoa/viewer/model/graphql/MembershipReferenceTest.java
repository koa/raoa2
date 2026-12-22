package ch.bergturbenthal.raoa.viewer.model.graphql;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

import graphql.GraphQLContext;
import graphql.scalars.ExtendedScalars;
import java.time.Instant;
import java.util.Locale;
import org.junit.jupiter.api.Test;

class MembershipReferenceTest {
    @Test
    void timesAreSerializedByTheDateTimeScalar() {
        final Instant from = Instant.parse("2026-12-16T00:00:00Z");
        final GroupMembershipReference group = new GroupMembershipReference(from, null, null);
        assertEquals("2026-12-16T00:00:00.000Z", ExtendedScalars.DateTime.getCoercing().serialize(group.getFrom(),
                GraphQLContext.getDefault(), Locale.ROOT));
        assertNull(group.getUntil());
        final UserMembershipReference user = new UserMembershipReference(null, from, null);
        assertNull(user.getFrom());
        assertEquals("2026-12-16T00:00:00.000Z", ExtendedScalars.DateTime.getCoercing().serialize(user.getUntil(),
                GraphQLContext.getDefault(), Locale.ROOT));
    }
}
