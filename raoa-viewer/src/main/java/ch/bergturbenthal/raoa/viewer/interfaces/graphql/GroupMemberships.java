package ch.bergturbenthal.raoa.viewer.interfaces.graphql;

import ch.bergturbenthal.raoa.elastic.model.GroupMembership;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.UUID;

/**
 * Time ranges of the membership of a user in the groups. A range is half open {@code [from, until)}, a missing bound is
 * open. A user has any number of ranges per group; they never overlap or touch.
 */
final class GroupMemberships {
    private GroupMemberships() {
    }

    /** Adds the range; overlapping and touching ranges of the group are merged, separate ones stay. */
    static Set<GroupMembership> add(final Set<GroupMembership> existing, final UUID group, final Instant from,
            final Instant until) {
        final Set<GroupMembership> result = new HashSet<>();
        final List<GroupMembership> ofGroup = new ArrayList<>();
        for (final GroupMembership membership : existing) {
            if (group.equals(membership.getGroup()))
                ofGroup.add(membership);
            else
                result.add(membership);
        }
        ofGroup.add(GroupMembership.builder().group(group).from(from).until(until).build());
        ofGroup.sort(Comparator.comparing(GroupMemberships::begin));
        Instant begin = null;
        Instant end = null;
        for (final GroupMembership membership : ofGroup) {
            if (begin == null) {
                begin = begin(membership);
                end = end(membership);
            } else if (begin(membership).isAfter(end)) {
                result.add(range(group, begin, end));
                begin = begin(membership);
                end = end(membership);
            } else if (end(membership).isAfter(end)) {
                end = end(membership);
            }
        }
        result.add(range(group, begin, end));
        return result;
    }

    /** Removes the range from the group; a range that reaches beyond it is cut. */
    static Set<GroupMembership> remove(final Set<GroupMembership> existing, final UUID group, final Instant from,
            final Instant until) {
        final Instant cutBegin = from == null ? Instant.MIN : from;
        final Instant cutEnd = until == null ? Instant.MAX : until;
        final Set<GroupMembership> result = new HashSet<>();
        for (final GroupMembership membership : existing) {
            if (!group.equals(membership.getGroup())) {
                result.add(membership);
                continue;
            }
            final Instant begin = begin(membership);
            final Instant end = end(membership);
            if (begin.isBefore(cutBegin))
                result.add(range(group, begin, end.isBefore(cutBegin) ? end : cutBegin));
            if (end.isAfter(cutEnd))
                result.add(range(group, begin.isAfter(cutEnd) ? begin : cutEnd, end));
        }
        return result;
    }

    private static Instant begin(final GroupMembership membership) {
        return membership.getFrom() == null ? Instant.MIN : membership.getFrom();
    }

    private static Instant end(final GroupMembership membership) {
        return membership.getUntil() == null ? Instant.MAX : membership.getUntil();
    }

    private static GroupMembership range(final UUID group, final Instant begin, final Instant end) {
        return GroupMembership.builder().group(group).from(Instant.MIN.equals(begin) ? null : begin)
                .until(Instant.MAX.equals(end) ? null : end).build();
    }
}
