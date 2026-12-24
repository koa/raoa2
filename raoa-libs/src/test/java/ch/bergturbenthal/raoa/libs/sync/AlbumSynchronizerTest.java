package ch.bergturbenthal.raoa.libs.sync;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import ch.bergturbenthal.raoa.libs.service.impl.TransferLease;
import ch.bergturbenthal.raoa.libs.sync.AlbumSynchronizer.AlbumResult;
import ch.bergturbenthal.raoa.libs.sync.AlbumSynchronizer.KnownConflict;
import ch.bergturbenthal.raoa.libs.sync.AlbumSynchronizer.Outcome;
import ch.bergturbenthal.raoa.libs.sync.AlbumSynchronizer.Report;
import ch.bergturbenthal.raoa.libs.sync.AlbumSynchronizer.Selection;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicInteger;
import org.eclipse.jgit.api.Git;
import org.eclipse.jgit.lib.Repository;
import org.eclipse.jgit.revwalk.RevCommit;
import org.eclipse.jgit.transport.RefSpec;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

/** Runs the synchronization with real repositories; the "other instance" is a directory with working repositories. */
class AlbumSynchronizerTest {
    private static final String TRACKING = "refs/raoa/peer/test/master";

    private Path base;
    private Path remoteDir;
    private Path localRoot;
    private final Map<UUID, Path> remoteRepos = new HashMap<>();
    private final Map<UUID, Path> local = new HashMap<>();
    private final AtomicInteger fetches = new AtomicInteger();
    private final AtomicInteger failuresLeft = new AtomicInteger();
    private TransferLease lease;

    @BeforeEach
    void setUp() throws Exception {
        base = Files.createTempDirectory("sync");
        remoteDir = Files.createDirectory(base.resolve("remote"));
        localRoot = Files.createDirectory(base.resolve("local"));
        lease = new TransferLease();
    }

    @AfterEach
    void tearDown() throws Exception {
        lease.close();
        try (var files = Files.walk(base)) {
            files.sorted(Comparator.reverseOrder()).map(Path::toFile).forEach(File::delete);
        }
    }

    private AlbumSynchronizer.Transport transport() {
        return (target, albumId, trackingRef) -> {
            fetches.incrementAndGet();
            if (failuresLeft.getAndUpdate(n -> Math.max(0, n - 1)) > 0)
                throw new IOException("connection reset");
            try (Git git = new Git(target)) {
                git.fetch().setRemote(remoteRepos.get(albumId).toString())
                        .setRefSpecs(new RefSpec("+refs/heads/master:" + trackingRef)).call();
            } catch (org.eclipse.jgit.api.errors.GitAPIException e) {
                throw new IOException(e);
            }
        };
    }

    private AlbumSynchronizer synchronizer(final int attempts) {
        return new AlbumSynchronizer(localRoot, transport(), TRACKING, lease, attempts, Duration.ZERO);
    }

    /** An album of the other instance: a working repository with one commit. */
    private Git remoteAlbum(final UUID id, final String name) throws Exception {
        final Path dir = remoteDir.resolve(id.toString());
        final Git git = Git.init().setDirectory(dir.toFile()).setInitialBranch("master").call();
        remoteRepos.put(id, dir.resolve(".git"));
        commit(git, name + "-1.txt");
        return git;
    }

    private static RevCommit commit(final Git git, final String file) throws Exception {
        Files.writeString(git.getRepository().getWorkTree().toPath().resolve(file), file);
        git.add().addFilepattern(file).call();
        return git.commit().setMessage(file).setSign(false).setAuthor("t", "t@example.org")
                .setCommitter("t", "t@example.org").call();
    }

    private AlbumHead head(final UUID id, final String path, final Git git, final int ageDays) throws Exception {
        final String head = git.getRepository().resolve("refs/heads/master").name();
        return new AlbumHead(id, path, head, Instant.parse("2026-12-01T00:00:00Z").minusSeconds(ageDays * 86400L));
    }

    /** The same album here: a bare clone of the other instance's current state. */
    private Path localCopy(final UUID id, final String path) throws Exception {
        final Path dir = localRoot.resolve(path + ".git");
        Files.createDirectories(dir.getParent());
        Git.cloneRepository().setURI(remoteRepos.get(id).toString()).setDirectory(dir.toFile()).setBare(true)
                .setBranch("master").call().close();
        local.put(id, dir);
        return dir;
    }

    private static String masterOf(final Path dir) throws Exception {
        try (Repository repository = Git.open(dir.toFile()).getRepository()) {
            final var id = repository.resolve("refs/heads/master");
            return id == null ? null : id.name();
        }
    }

    private static AlbumResult only(final Report report, final UUID id) {
        return report.albums().stream().filter(a -> a.albumId().equals(id)).findFirst().orElseThrow();
    }

    private static AlbumHead repacking(final AlbumHead head) {
        return new AlbumHead(head.id(), head.path(), head.head(), head.headTime(), true, head.albumTime());
    }

    @Test
    void anAlbumThatTheOtherInstanceRepacksIsNotFetchedAndNotAFailure() throws Exception {
        final UUID fresh = UUID.randomUUID();
        final Git freshGit = remoteAlbum(fresh, "n");
        final UUID behind = UUID.randomUUID();
        final Git behindGit = remoteAlbum(behind, "b");
        final Path behindDir = localCopy(behind, "2026/behind");
        final String before = masterOf(behindDir);
        commit(behindGit, "b-2.txt");

        final Report report = synchronizer(3).sync(List.of(repacking(head(fresh, "2026/fresh", freshGit, 1)),
                repacking(head(behind, "2026/behind", behindGit, 1))), local, Selection.ALL, List.of(), 2);

        assertEquals(Outcome.REPACKING, only(report, fresh).outcome());
        assertEquals(Outcome.REPACKING, only(report, behind).outcome());
        assertEquals(0, report.count(Outcome.FAILED));
        // told, so nothing was asked of the other side: no transfer and no attempts
        assertEquals(0, fetches.get());
        assertFalse(Files.exists(localRoot.resolve("2026/fresh.git")));
        assertFalse(Files.exists(localRoot.resolve("2026/fresh.git-partial")));
        assertEquals(before, masterOf(behindDir));

        // the next run, when the repack is over
        final Report next = synchronizer(3).sync(
                List.of(head(fresh, "2026/fresh", freshGit, 1), head(behind, "2026/behind", behindGit, 1)), local,
                Selection.ALL, List.of(), 2);
        assertEquals(Outcome.UPDATED, only(next, fresh).outcome());
        assertEquals(Outcome.UPDATED, only(next, behind).outcome());
    }

    @Test
    void anAlbumThatNeedsNoTransferIsInSyncWhileTheOtherInstanceRepacksIt() throws Exception {
        final UUID id = UUID.randomUUID();
        final Git git = remoteAlbum(id, "s");
        localCopy(id, "2026/same");

        final Report report = synchronizer(1).sync(List.of(repacking(head(id, "2026/same", git, 1))), local,
                Selection.ALL, List.of(), 1);

        assertEquals(Outcome.IN_SYNC, only(report, id).outcome());
        assertEquals(0, fetches.get());
    }

    @Test
    void tellsHowManyAlbumsItLooksAtAndEachThatIsDone() throws Exception {
        final UUID same = UUID.randomUUID();
        final Git sameGit = remoteAlbum(same, "s");
        localCopy(same, "2026/same");
        final UUID fresh = UUID.randomUUID();
        final Git freshGit = remoteAlbum(fresh, "n");
        final UUID old = UUID.randomUUID();
        final Git oldGit = remoteAlbum(old, "o");
        final java.util.concurrent.atomic.AtomicInteger planned = new java.util.concurrent.atomic.AtomicInteger(-1);
        final List<UUID> done = java.util.Collections.synchronizedList(new java.util.ArrayList<>());

        synchronizer(1).sync(
                List.of(head(same, "2026/same", sameGit, 2), head(fresh, "2026/fresh", freshGit, 1),
                        head(old, "2026/old", oldGit, 3)),
                local, new Selection(1, null), List.of(), 2, new AlbumSynchronizer.Progress() {
                    @Override
                    public void planned(final int albums) {
                        planned.set(albums);
                    }

                    @Override
                    public void done(final AlbumSynchronizer.AlbumResult result) {
                        done.add(result.albumId());
                    }
                });

        assertEquals(2, planned.get(), "the held album and one new one (limit 1), not the one left out");
        assertEquals(2, done.size(), done.toString());
        assertTrue(done.contains(same));
    }

    @Test
    void aFailedTransferWithoutThatNoticeStaysAFailure() throws Exception {
        final UUID id = UUID.randomUUID();
        final Git git = remoteAlbum(id, "f");
        failuresLeft.set(3);

        final Report report = synchronizer(3).sync(List.of(head(id, "2026/failing", git, 1)), local, Selection.ALL,
                List.of(), 1);

        // a refused transfer (e.g. a 503) is only known to have failed, not why
        assertEquals(Outcome.FAILED, only(report, id).outcome());
        assertEquals(3, fetches.get());
    }

    @Test
    void takesANewAlbumAndLeavesNoPartialDirectory() throws Exception {
        final UUID id = UUID.randomUUID();
        final Git git = remoteAlbum(id, "a");
        final Report report = synchronizer(1).sync(List.of(head(id, "2026/new", git, 1)), local, Selection.ALL,
                List.of(), 2);

        assertEquals(Outcome.UPDATED, only(report, id).outcome());
        final Path dir = localRoot.resolve("2026/new.git");
        assertEquals(git.getRepository().resolve("refs/heads/master").name(), masterOf(dir));
        assertFalse(Files.exists(localRoot.resolve("2026/new.git-partial")));
        try (Git result = Git.open(dir.toFile())) {
            assertEquals("refs/heads/master", result.getRepository().exactRef("HEAD").getTarget().getName());
        }
    }

    @Test
    void bringsAnAlbumUpToDateAndRecognizesTheOthers() throws Exception {
        final UUID behind = UUID.randomUUID();
        final UUID same = UUID.randomUUID();
        final UUID ahead = UUID.randomUUID();
        final Git behindGit = remoteAlbum(behind, "b");
        final Git sameGit = remoteAlbum(same, "s");
        final Git aheadGit = remoteAlbum(ahead, "h");
        final Path behindDir = localCopy(behind, "x/behind");
        localCopy(same, "x/same");
        final Path aheadDir = localCopy(ahead, "x/ahead");
        // the other instance moved on in "behind"
        commit(behindGit, "b-2.txt");
        // this instance moved on in "ahead": its copy gets a commit that the other one does not have
        final AlbumHead aheadRemote = head(ahead, "x/ahead", aheadGit, 0);
        try (Git g = Git.cloneRepository().setURI(aheadDir.toString()).setDirectory(base.resolve("w").toFile())
                .call()) {
            commit(g, "h-2.txt");
            g.push().setRemote("origin").add("master").call();
        }
        fetches.set(0);

        final Report report = synchronizer(1).sync(
                List.of(head(behind, "x/behind", behindGit, 0), head(same, "x/same", sameGit, 0), aheadRemote), local,
                Selection.ALL, List.of(), 2);

        assertEquals(Outcome.UPDATED, only(report, behind).outcome());
        assertEquals(behindGit.getRepository().resolve("refs/heads/master").name(), masterOf(behindDir));
        assertEquals(Outcome.IN_SYNC, only(report, same).outcome());
        assertEquals(Outcome.AHEAD, only(report, ahead).outcome());
        // only the album that is behind needs a transfer: the same one and the one that is ahead are known already
        assertEquals(1, fetches.get());
    }

    @Test
    void reportsAConflictAndDoesNotFetchItAgainUntilSomethingChanges() throws Exception {
        final UUID id = UUID.randomUUID();
        final Git remote = remoteAlbum(id, "c");
        final Path dir = localCopy(id, "x/conflict");
        commit(remote, "c-2-there.txt");
        try (Git g = Git.cloneRepository().setURI(dir.toString()).setDirectory(base.resolve("w").toFile()).call()) {
            commit(g, "c-2-here.txt");
            g.push().setRemote("origin").add("master").call();
        }
        final String hereBefore = masterOf(dir);
        final AlbumHead offered = head(id, "x/conflict", remote, 0);
        fetches.set(0);

        final Report first = synchronizer(1).sync(List.of(offered), local, Selection.ALL, List.of(), 1);
        assertEquals(Outcome.CONFLICT, only(first, id).outcome());
        assertEquals(hereBefore, only(first, id).localHead());
        assertEquals(offered.head(), only(first, id).remoteHead());
        assertEquals(hereBefore, masterOf(dir), "nothing is merged or moved");
        assertEquals(1, fetches.get());

        final Report second = synchronizer(1).sync(List.of(offered), local, Selection.ALL,
                List.of(new KnownConflict(id, hereBefore, offered.head())), 1);
        assertEquals(Outcome.CONFLICT, only(second, id).outcome());
        // the commit of the other side is there already (tracking ref), so there is no transfer in any case
        assertEquals(1, fetches.get());
    }

    @Test
    void divergedPolledDataIsMergedAndTheOtherSideCatchesUp() throws Exception {
        final UUID id = UUID.randomUUID();
        final Git remote = remoteAlbum(id, "p");
        final Path dir = localCopy(id, "x/polled");
        Files.writeString(remote.getRepository().getWorkTree().toPath().resolve(".fnch.json"),
                "{\"riders\":[1,2],\"fetchedAt\":\"2026-12-01T11:00:00Z\"}");
        remote.add().addFilepattern(".fnch.json").call();
        remote.commit().setMessage("poll there").setSign(false).setAuthor("t", "t@example.org")
                .setCommitter("t", "t@example.org").call();
        try (Git g = Git.cloneRepository().setURI(dir.toString()).setDirectory(base.resolve("w").toFile()).call()) {
            Files.writeString(base.resolve("w/.fnch.json"), "{\"riders\":[1],\"fetchedAt\":\"2026-12-01T10:00:00Z\"}");
            g.add().addFilepattern(".fnch.json").call();
            g.commit().setMessage("poll here").setSign(false).setAuthor("t", "t@example.org")
                    .setCommitter("t", "t@example.org").call();
            commit(g, "p-photo.txt");
            g.push().setRemote("origin").add("master").call();
        }
        final AlbumHead offered = head(id, "x/polled", remote, 0);

        final Report report = synchronizer(1).sync(List.of(offered), local, Selection.ALL, List.of(), 1);

        assertEquals(Outcome.UPDATED, only(report, id).outcome());
        final String merged = masterOf(dir);
        assertFalse(merged.equals(offered.head()));
        // the other instance merges the same two commits to the same commit: here it is nothing to fetch any more
        final AlbumHead again = new AlbumHead(id, "x/polled", offered.head(), offered.headTime());
        assertEquals(Outcome.AHEAD,
                only(synchronizer(1).sync(List.of(again), local, Selection.ALL, List.of(), 1), id).outcome());
        try (Git g = Git.open(dir.toFile())) {
            final var tree = org.eclipse.jgit.treewalk.TreeWalk.forPath(g.getRepository(), ".fnch.json",
                    new org.eclipse.jgit.revwalk.RevWalk(g.getRepository())
                            .parseCommit(g.getRepository().resolve("master")).getTree());
            assertTrue(new String(g.getRepository().open(tree.getObjectId(0)).getBytes()).contains("[1,2]"));
        }
    }

    @Test
    void aConflictBecomesAheadWhenTheOtherCommitIsMergedIn() throws Exception {
        final UUID id = UUID.randomUUID();
        final Git remote = remoteAlbum(id, "m");
        final Path dir = localCopy(id, "x/merged");
        commit(remote, "m-there.txt");
        try (Git g = Git.cloneRepository().setURI(dir.toString()).setDirectory(base.resolve("w").toFile()).call()) {
            commit(g, "m-here.txt");
            g.push().setRemote("origin").add("master").call();
        }
        final AlbumHead offered = head(id, "x/merged", remote, 0);
        assertEquals(Outcome.CONFLICT,
                only(synchronizer(1).sync(List.of(offered), local, Selection.ALL, List.of(), 1), id).outcome());

        // the user merges on a clone and pushes back
        try (Git g = Git.cloneRepository().setURI(dir.toString()).setDirectory(base.resolve("merge").toFile()).call()) {
            g.fetch().setRemote(remoteRepos.get(id).toString())
                    .setRefSpecs(new RefSpec("refs/heads/master:refs/remotes/o/master")).call();
            g.merge().include(g.getRepository().resolve("refs/remotes/o/master")).setCommit(true).call();
            g.push().setRemote("origin").add("master").call();
        }
        assertEquals(Outcome.AHEAD,
                only(synchronizer(1).sync(List.of(offered), local, Selection.ALL, List.of(), 1), id).outcome());
    }

    @Test
    void selectsTheNewestNewAlbumsButAlwaysTheMetadata() throws Exception {
        final List<AlbumHead> offered = new ArrayList<>();
        final Map<String, UUID> ids = new HashMap<>();
        for (final String[] album : new String[][] { { "old", "400" }, { "mid", "20" }, { "new", "1" },
                { ".meta", "900" } }) {
            final UUID id = UUID.randomUUID();
            ids.put(album[0], id);
            offered.add(head(id, album[0].equals(".meta") ? ".meta" : "2026/" + album[0], remoteAlbum(id, album[0]),
                    Integer.parseInt(album[1])));
        }

        final Report limited = synchronizer(1).sync(offered, local, new Selection(1, null), List.of(), 2);
        assertEquals(Outcome.UPDATED, only(limited, ids.get("new")).outcome());
        assertEquals(Outcome.UPDATED, only(limited, ids.get(".meta")).outcome());
        assertEquals(Outcome.NOT_SELECTED, only(limited, ids.get("mid")).outcome());
        assertEquals(Outcome.NOT_SELECTED, only(limited, ids.get("old")).outcome());
        assertFalse(Files.exists(localRoot.resolve("2026/mid.git")));
        assertEquals(".meta", limited.albums().get(0).path(), "the metadata is first");

        final Report since = synchronizer(1).sync(offered, new HashMap<>(),
                new Selection(null, Instant.parse("2026-12-01T00:00:00Z").minusSeconds(30 * 86400L)), List.of(), 2);
        assertEquals(Outcome.UPDATED, only(since, ids.get("mid")).outcome());
        assertEquals(Outcome.NOT_SELECTED, only(since, ids.get("old")).outcome());
    }

    @Test
    void anOldAlbumThatWasChangedLatelyIsStillOld() throws Exception {
        final Instant now = Instant.parse("2026-12-01T00:00:00Z");
        final UUID touched = UUID.randomUUID();
        final Git touchedGit = remoteAlbum(touched, "t");
        final UUID recent = UUID.randomUUID();
        final Git recentGit = remoteAlbum(recent, "r");
        // an album of 2014 whose last commit is from yesterday (a cover, fetched results, a merge), and one of 2026;
        // the instance says by which timestamp the album is sorted
        final AlbumHead old2014 = new AlbumHead(touched, "2014/touched",
                touchedGit.getRepository().resolve("refs/heads/master").name(), now.minusSeconds(86400), null,
                Instant.parse("2014-06-01T00:00:00Z"));
        final AlbumHead new2026 = new AlbumHead(recent, "2026/recent",
                recentGit.getRepository().resolve("refs/heads/master").name(), now.minusSeconds(86400), null,
                Instant.parse("2026-11-20T00:00:00Z"));

        final Report report = synchronizer(1).sync(List.of(old2014, new2026), local,
                new Selection(null, Instant.parse("2025-01-01T00:00:00Z")), List.of(), 2);

        assertEquals(Outcome.NOT_SELECTED, only(report, touched).outcome());
        assertEquals(Outcome.UPDATED, only(report, recent).outcome());
        assertFalse(Files.exists(localRoot.resolve("2014/touched.git")));

        // the ranking by the newest ones counts by the same time (start again without the album fetched above)
        try (var files = Files.walk(localRoot.resolve("2026"))) {
            files.sorted(Comparator.reverseOrder()).map(Path::toFile).forEach(File::delete);
        }
        final Report limited = synchronizer(1).sync(List.of(old2014, new2026), new HashMap<>(), new Selection(1, null),
                List.of(), 2);
        assertEquals(Outcome.NOT_SELECTED, only(limited, touched).outcome());
        assertEquals(Outcome.UPDATED, only(limited, recent).outcome());
    }

    @Test
    void anInstanceThatDoesNotTellWhenAnAlbumWasMadeFallsBackToItsLastChange() {
        final AlbumHead head = new AlbumHead(UUID.randomUUID(), "a", "b", Instant.parse("2026-01-01T00:00:00Z"));
        assertEquals(Instant.parse("2026-01-01T00:00:00Z"), head.age());
    }

    @Test
    void anAlbumOutsideTheNewestOnesIsNotFetchedAgainWhenRemoved() throws Exception {
        final List<AlbumHead> offered = new ArrayList<>();
        final Map<String, UUID> ids = new HashMap<>();
        for (final String[] album : new String[][] { { "old", "400" }, { "mid", "20" }, { "new", "1" } }) {
            final UUID id = UUID.randomUUID();
            ids.put(album[0], id);
            offered.add(head(id, "2026/" + album[0], remoteAlbum(id, album[0]), Integer.parseInt(album[1])));
        }
        final Selection one = new Selection(1, null);
        synchronizer(1).sync(offered, local, one, List.of(), 1);
        assertTrue(Files.exists(localRoot.resolve("2026/new.git")));

        // nothing is held (new was removed): only the newest one comes back, not the next album: the limit is about the
        // newest ones of the other instance
        final Report second = synchronizer(1).sync(offered, new HashMap<>(), one, List.of(), 1);
        assertEquals(Outcome.NOT_SELECTED, only(second, ids.get("mid")).outcome());
        assertFalse(Files.exists(localRoot.resolve("2026/mid.git")));
        assertFalse(Files.exists(localRoot.resolve("2026/old.git")));
    }

    @Test
    void anEmptyRepositoryAtTheSamePathIsFilled() throws Exception {
        final UUID id = UUID.randomUUID();
        final Git remote = remoteAlbum(id, "meta");
        Git.init().setDirectory(localRoot.resolve(".meta.git").toFile()).setBare(true).call().close();

        final Report report = synchronizer(1).sync(List.of(head(id, ".meta", remote, 0)), local, Selection.ALL,
                List.of(), 1);

        assertEquals(Outcome.UPDATED, only(report, id).outcome(), report.toString());
        assertEquals(remote.getRepository().resolve("refs/heads/master").name(),
                masterOf(localRoot.resolve(".meta.git")));
    }

    @Test
    void doesNotOverwriteAnotherAlbumAtTheSamePath() throws Exception {
        final UUID id = UUID.randomUUID();
        final UUID other = UUID.randomUUID();
        final Git remote = remoteAlbum(id, "x");
        remoteAlbum(other, "y");
        localCopy(other, "2026/taken");

        final Report report = synchronizer(1).sync(List.of(head(id, "2026/taken", remote, 0)), local, Selection.ALL,
                List.of(), 1);

        assertEquals(Outcome.FAILED, only(report, id).outcome());
        assertEquals(masterOf(remoteRepos.get(other)), masterOf(localRoot.resolve("2026/taken.git")));
    }

    @Test
    void refusesAPathThatLeavesTheDirectory() throws Exception {
        final UUID id = UUID.randomUUID();
        final Git remote = remoteAlbum(id, "evil");

        final Report report = synchronizer(1).sync(List.of(head(id, "../outside", remote, 0)), local, Selection.ALL,
                List.of(), 1);

        assertEquals(Outcome.FAILED, only(report, id).outcome());
        assertFalse(Files.exists(base.resolve("outside.git")));
    }

    @Test
    void triesAFailedFetchAgainAndRemovesWhatWasStarted() throws Exception {
        final UUID id = UUID.randomUUID();
        final Git remote = remoteAlbum(id, "r");
        final AlbumHead offered = head(id, "2026/retry", remote, 0);

        failuresLeft.set(2);
        assertEquals(Outcome.UPDATED,
                only(synchronizer(3).sync(List.of(offered), local, Selection.ALL, List.of(), 1), id).outcome());
        assertEquals(3, fetches.get());

        final UUID id2 = UUID.randomUUID();
        final AlbumHead offered2 = head(id2, "2026/hopeless", remoteAlbum(id2, "h"), 0);
        failuresLeft.set(10);
        fetches.set(0);
        final AlbumResult failed = only(synchronizer(2).sync(List.of(offered2), local, Selection.ALL, List.of(), 1),
                id2);
        assertEquals(Outcome.FAILED, failed.outcome());
        assertEquals("connection reset", failed.message());
        assertEquals(2, fetches.get());
        assertFalse(Files.exists(localRoot.resolve("2026/hopeless.git")));
        assertFalse(Files.exists(localRoot.resolve("2026/hopeless.git-partial")));
    }

    @Test
    void doesNotFetchIntoARepositoryThatIsBeingRepacked() throws Exception {
        final UUID id = UUID.randomUUID();
        final Git remote = remoteAlbum(id, "p");
        final Path dir = localCopy(id, "x/packed");
        commit(remote, "p-2.txt");
        Files.createFile(dir.resolve(TransferLease.REPACK_LOCK));

        final Report report = synchronizer(2).sync(List.of(head(id, "x/packed", remote, 0)), local, Selection.ALL,
                List.of(), 1);

        // a known cause that takes far longer than a run: no attempts, no failure, the next run tries again
        assertEquals(Outcome.REPACKING, only(report, id).outcome());
        assertEquals(0, fetches.get());
        assertNotNull(only(report, id).message());
        assertNull(only(report, id).localHead());
        assertTrue(only(report, id).message().contains("repack"));
    }
}
