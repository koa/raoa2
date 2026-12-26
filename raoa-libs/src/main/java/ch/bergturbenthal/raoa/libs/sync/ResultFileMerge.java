package ch.bergturbenthal.raoa.libs.sync;

import ch.bergturbenthal.raoa.libs.service.impl.FnchService;
import ch.bergturbenthal.raoa.libs.service.impl.StarFiles;
import ch.bergturbenthal.raoa.libs.service.impl.TimescoringService;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import java.io.IOException;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.SortedSet;
import java.util.TreeSet;
import org.eclipse.jgit.dircache.DirCache;
import org.eclipse.jgit.dircache.DirCacheBuilder;
import org.eclipse.jgit.dircache.DirCacheEntry;
import org.eclipse.jgit.lib.CommitBuilder;
import org.eclipse.jgit.lib.Constants;
import org.eclipse.jgit.lib.FileMode;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.lib.ObjectInserter;
import org.eclipse.jgit.lib.PersonIdent;
import org.eclipse.jgit.lib.Repository;
import org.eclipse.jgit.merge.MergeStrategy;
import org.eclipse.jgit.merge.ResolveMerger;
import org.eclipse.jgit.revwalk.RevCommit;
import org.eclipse.jgit.revwalk.RevWalk;
import org.eclipse.jgit.treewalk.TreeWalk;

/**
 * Merges two diverged commits of an album when that is safe: git's own three-way merge of the files that only one side
 * changed, and, for the hidden files with data of external sources ({@code .fnch.json}, {@code .timescoring.json}), the
 * newer copy ({@code fetchedAt}). Both instances poll those sources, so both commit them independently and the files
 * differ at every merge.
 * <p>
 * The merge commit is the same on both instances: fixed author, the later of the two commit times, the parents in the
 * order of their ids, and a rule for the winner that does not depend on the side (the later {@code fetchedAt}, on a tie
 * the larger content). So when the other instance merges the same two commits it gets the same commit and the two are
 * in sync, instead of two merge commits that conflict again.
 * <p>
 * The star files of the persons ({@code .stars/<user>.json}, {@link StarFiles}) are merged as well: a star file that
 * only one side changed is taken from that side (git's merge), one that both sides changed becomes the union of both
 * (in doubt the star is set; a person can only collide with their own changes).
 * <p>
 * Only when at least one of the two sides changed nothing but those files (the other side may have changed anything:
 * its files are taken as they are). When both sides changed other files, a person decides: the result is empty. The
 * message of the merge commit stays the same as before the stars, so that an instance of the older version makes the
 * same commit of two sides that changed only result files.
 */
final class ResultFileMerge {
    /** the files that are replaced by the newer copy */
    static final Set<String> RESULT_FILES = Set.of(FnchService.FILENAME, TimescoringService.FILENAME);
    private static final String CHANGED = "fetchedAt";
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private ResultFileMerge() {
    }

    /** The merge commit of the two, written to the repository; empty if a person has to decide. */
    static Optional<ObjectId> merge(final Repository repository, final ObjectId one, final ObjectId other)
            throws IOException {
        final ObjectId first = one.name().compareTo(other.name()) <= 0 ? one : other;
        final ObjectId second = first == one ? other : one;
        try (RevWalk walk = new RevWalk(repository);
                ObjectInserter inserter = repository.newObjectInserter()) {
            final RevCommit a = walk.parseCommit(first);
            final RevCommit b = walk.parseCommit(second);
            final RevCommit base = mergeBase(walk, a, b);
            if (base == null || !(onlyMergeableFiles(repository, base, a) || onlyMergeableFiles(repository, base, b)))
                return Optional.empty();
            // star files that both sides changed: the union, in place of both copies (a line merge of the two lists
            // could leave a broken array, and the union is the same on both instances)
            final Map<String, ObjectId> stars = new HashMap<>();
            for (final String path : changedOnBothSides(repository, base, a, b))
                if (StarFiles.isStarFile(path))
                    stars.put(path, inserter.insert(Constants.OBJ_BLOB,
                            StarFiles.format(union(read(repository, a, path), read(repository, b, path)))));
            final RevCommit left;
            final RevCommit right;
            if (stars.isEmpty()) {
                left = a;
                right = b;
            } else {
                left = walk.parseCommit(withFiles(repository, inserter, a, stars));
                right = walk.parseCommit(withFiles(repository, inserter, b, stars));
                inserter.flush();
            }
            ObjectId tree;
            final ResolveMerger plain = merger(repository);
            if (plain.merge(left, right)) {
                tree = plain.getResultTreeId();
            } else {
                if (plain.getFailingPaths() != null && !plain.getFailingPaths().isEmpty())
                    return Optional.empty();
                final List<String> unmerged = plain.getUnmergedPaths();
                if (unmerged.isEmpty() || !RESULT_FILES.containsAll(unmerged))
                    return Optional.empty();
                final Map<String, ObjectId> winners = new HashMap<>();
                for (final String path : unmerged) {
                    final Optional<ObjectId> winner = newer(repository, inserter, left, right, path);
                    if (winner.isEmpty())
                        return Optional.empty();
                    winners.put(path, winner.get());
                }
                // both sides get the winner in place of their own copy: then the files no longer conflict
                final ObjectId sideA = withFiles(repository, inserter, left, winners);
                final ObjectId sideB = withFiles(repository, inserter, right, winners);
                inserter.flush();
                final ResolveMerger second2 = merger(repository);
                if (!second2.merge(sideA, sideB))
                    return Optional.empty();
                tree = second2.getResultTreeId();
            }
            final CommitBuilder commit = new CommitBuilder();
            final Instant timeA = a.getCommitterIdent().getWhenAsInstant();
            final Instant timeB = b.getCommitterIdent().getWhenAsInstant();
            final PersonIdent ident = new PersonIdent("raoa", "raoa@localhost", timeA.isAfter(timeB) ? timeA : timeB,
                    java.time.ZoneOffset.UTC);
            commit.setAuthor(ident);
            commit.setCommitter(ident);
            commit.setTreeId(tree);
            commit.setParentIds(a, b);
            commit.setMessage("merge the data of external sources of two instances");
            final ObjectId id = inserter.insert(commit);
            inserter.flush();
            return Optional.of(id);
        }
    }

    private static RevCommit mergeBase(final RevWalk walk, final RevCommit a, final RevCommit b) throws IOException {
        walk.reset();
        walk.setRevFilter(org.eclipse.jgit.revwalk.filter.RevFilter.MERGE_BASE);
        walk.markStart(walk.parseCommit(a));
        walk.markStart(walk.parseCommit(b));
        final RevCommit base = walk.next();
        walk.reset();
        walk.setRevFilter(org.eclipse.jgit.revwalk.filter.RevFilter.ALL);
        return base == null ? null : walk.parseCommit(base);
    }

    /** Whether the commit differs from the base only in the files of external sources and in star files. */
    private static boolean onlyMergeableFiles(final Repository repository, final RevCommit base, final RevCommit commit)
            throws IOException {
        try (TreeWalk walk = new TreeWalk(repository)) {
            walk.addTree(base.getTree());
            walk.addTree(commit.getTree());
            walk.setRecursive(true);
            while (walk.next())
                if (!walk.idEqual(0, 1) || walk.getRawMode(0) != walk.getRawMode(1))
                    if (!isMergeable(walk.getPathString()))
                        return false;
        }
        return true;
    }

    static boolean isMergeable(final String path) {
        return RESULT_FILES.contains(path) || StarFiles.isStarFile(path);
    }

    /** The paths that both commits changed against the base (also added or deleted) and that differ between them. */
    private static List<String> changedOnBothSides(final Repository repository, final RevCommit base, final RevCommit a,
            final RevCommit b) throws IOException {
        final List<String> paths = new ArrayList<>();
        try (TreeWalk walk = new TreeWalk(repository)) {
            walk.addTree(base.getTree());
            walk.addTree(a.getTree());
            walk.addTree(b.getTree());
            walk.setRecursive(true);
            while (walk.next())
                if (!walk.idEqual(0, 1) && !walk.idEqual(0, 2) && !walk.idEqual(1, 2))
                    paths.add(walk.getPathString());
        }
        return paths;
    }

    /**
     * The stars of both copies (a missing or unreadable copy counts as none): when both sides changed the stars of a
     * person, a star that one side has is kept (the user's rule: in doubt the star is set).
     */
    private static SortedSet<String> union(final byte[] one, final byte[] two) {
        final SortedSet<String> ids = new TreeSet<>();
        for (final byte[] content : new byte[][] { one, two })
            if (content != null)
                try {
                    ids.addAll(StarFiles.parse(content));
                } catch (IllegalArgumentException e) {
                    // a broken copy adds nothing
                }
        return ids;
    }

    private static ResolveMerger merger(final Repository repository) {
        return (ResolveMerger) MergeStrategy.RECURSIVE.newMerger(repository, true);
    }

    /** The blob of the newer copy of a file; empty if one side has no regular file or the content is not usable. */
    private static Optional<ObjectId> newer(final Repository repository, final ObjectInserter inserter,
            final RevCommit a, final RevCommit b, final String path) throws IOException {
        final byte[] one = read(repository, a, path);
        final byte[] two = read(repository, b, path);
        if (one == null || two == null)
            return Optional.empty();
        final Instant timeOne = fetchedAt(one);
        final Instant timeTwo = fetchedAt(two);
        if (timeOne == null || timeTwo == null)
            return Optional.empty();
        final int byTime = timeOne.compareTo(timeTwo);
        final int order = byTime != 0 ? byTime : java.util.Arrays.compare(one, two);
        return Optional.of(inserter.insert(Constants.OBJ_BLOB, order >= 0 ? one : two));
    }

    private static Instant fetchedAt(final byte[] content) {
        try {
            final JsonNode node = MAPPER.readTree(content);
            return Instant.parse(node.path(CHANGED).asText());
        } catch (IOException | RuntimeException e) {
            return null;
        }
    }

    private static byte[] read(final Repository repository, final RevCommit commit, final String path)
            throws IOException {
        try (TreeWalk walk = TreeWalk.forPath(repository, path, commit.getTree())) {
            if (walk == null || (walk.getFileMode(0).getBits() & FileMode.TYPE_MASK) != FileMode.TYPE_FILE)
                return null;
            return repository.open(walk.getObjectId(0)).getBytes();
        }
    }

    /** A commit like the given one (its only parent), but with the given blobs at the given paths. */
    private static ObjectId withFiles(final Repository repository, final ObjectInserter inserter, final RevCommit base,
            final Map<String, ObjectId> files) throws IOException {
        final DirCache cache = DirCache.newInCore();
        final DirCacheBuilder builder = cache.builder();
        final List<String> done = new ArrayList<>();
        try (TreeWalk walk = new TreeWalk(repository)) {
            walk.addTree(base.getTree());
            walk.setRecursive(true);
            while (walk.next()) {
                final String path = walk.getPathString();
                final DirCacheEntry entry = new DirCacheEntry(path);
                entry.setFileMode(walk.getFileMode(0));
                entry.setObjectId(files.getOrDefault(path, walk.getObjectId(0)));
                builder.add(entry);
                done.add(path);
            }
        }
        // a file the commit does not have (one side deleted the stars of a person, the other changed them)
        for (final Map.Entry<String, ObjectId> file : files.entrySet())
            if (!done.contains(file.getKey())) {
                final DirCacheEntry entry = new DirCacheEntry(file.getKey());
                entry.setFileMode(FileMode.REGULAR_FILE);
                entry.setObjectId(file.getValue());
                builder.add(entry);
            }
        builder.finish();
        final ObjectId tree = cache.writeTree(inserter);
        final CommitBuilder commit = new CommitBuilder();
        final PersonIdent ident = new PersonIdent("raoa", "raoa@localhost", Instant.EPOCH, java.time.ZoneOffset.UTC);
        commit.setAuthor(ident);
        commit.setCommitter(ident);
        commit.setTreeId(tree);
        commit.setParentId(base);
        commit.setMessage("side");
        return inserter.insert(commit);
    }
}
