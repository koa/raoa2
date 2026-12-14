package ch.bergturbenthal.raoa.viewer.interfaces.graphql;

import static org.junit.jupiter.api.Assertions.assertEquals;

import ch.bergturbenthal.raoa.elastic.model.GroupMembership;
import java.time.Instant;
import java.util.Set;
import java.util.UUID;
import org.junit.jupiter.api.Test;

class GroupMembershipsTest {
    private static final UUID GROUP = UUID.randomUUID();
    private static final UUID OTHER = UUID.randomUUID();

    private static Instant day(final int day) {
        return Instant.parse("2026-01-01T00:00:00Z").plusSeconds(day * 86400L);
    }

    private static GroupMembership range(final UUID group, final Instant from, final Instant until) {
        return GroupMembership.builder().group(group).from(from).until(until).build();
    }

    @Test
    void separateRangesStayTwoRanges() {
        Set<GroupMembership> result = GroupMemberships.add(Set.of(), GROUP, day(1), day(3));
        result = GroupMemberships.add(result, GROUP, day(10), day(12));
        assertEquals(Set.of(range(GROUP, day(1), day(3)), range(GROUP, day(10), day(12))), result);
    }

    @Test
    void rangeBeforeTheExistingOneIsKept() {
        final Set<GroupMembership> result = GroupMemberships.add(Set.of(range(GROUP, day(10), day(12))), GROUP, day(1),
                day(3));
        assertEquals(Set.of(range(GROUP, day(1), day(3)), range(GROUP, day(10), day(12))), result);
    }

    @Test
    void overlappingAndTouchingRangesMerge() {
        Set<GroupMembership> result = GroupMemberships.add(Set.of(range(GROUP, day(1), day(5))), GROUP, day(3), day(8));
        assertEquals(Set.of(range(GROUP, day(1), day(8))), result);
        result = GroupMemberships.add(result, GROUP, day(8), day(9));
        assertEquals(Set.of(range(GROUP, day(1), day(9))), result);
    }

    @Test
    void anOpenRangeSwallowsTheOthers() {
        final Set<GroupMembership> result = GroupMemberships
                .add(Set.of(range(GROUP, day(1), day(5)), range(GROUP, day(7), day(9))), GROUP, null, null);
        assertEquals(Set.of(range(GROUP, null, null)), result);
    }

    @Test
    void otherGroupsAreNotTouched() {
        final GroupMembership other = range(OTHER, day(1), day(2));
        assertEquals(Set.of(other, range(GROUP, null, null)), GroupMemberships.add(Set.of(other), GROUP, null, null));
        assertEquals(Set.of(other),
                GroupMemberships.remove(Set.of(other, range(GROUP, null, null)), GROUP, null, null));
    }

    @Test
    void removeWithoutWindowRemovesEverything() {
        assertEquals(Set.of(), GroupMemberships.remove(Set.of(range(GROUP, day(1), day(5)), range(GROUP, day(7), null)),
                GROUP, null, null));
    }

    @Test
    void removeInTheMiddleSplits() {
        assertEquals(Set.of(range(GROUP, null, day(3)), range(GROUP, day(6), null)),
                GroupMemberships.remove(Set.of(range(GROUP, null, null)), GROUP, day(3), day(6)));
    }

    @Test
    void removeOutsideKeepsTheRange() {
        final Set<GroupMembership> existing = Set.of(range(GROUP, day(1), day(5)));
        assertEquals(existing, GroupMemberships.remove(existing, GROUP, day(7), day(9)));
        assertEquals(existing, GroupMemberships.remove(existing, GROUP, day(-4), day(0)));
    }
}
