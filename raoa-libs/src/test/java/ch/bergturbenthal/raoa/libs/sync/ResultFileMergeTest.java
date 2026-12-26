package ch.bergturbenthal.raoa.libs.sync;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import ch.bergturbenthal.raoa.libs.service.impl.StarFiles;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Comparator;
import java.util.List;
import java.util.Optional;
import org.eclipse.jgit.api.Git;
import org.eclipse.jgit.lib.ObjectId;
import org.eclipse.jgit.revwalk.RevCommit;
import org.eclipse.jgit.treewalk.TreeWalk;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

class ResultFileMergeTest {
    private Path dir;
    private Git git;
    private RevCommit start;

    @BeforeEach
    void setUp() throws Exception {
        dir = Files.createTempDirectory("merge");
        git = Git.init().setDirectory(dir.toFile()).setInitialBranch("master").call();
        start = commit("base.txt", "base", "base");
    }

    @AfterEach
    void tearDown() throws Exception {
        git.close();
        try (var files = Files.walk(dir)) {
            files.sorted(Comparator.reverseOrder()).map(Path::toFile).forEach(File::delete);
        }
    }

    private RevCommit commit(final String file, final String content, final String message) throws Exception {
        Files.createDirectories(dir.resolve(file).getParent());
        Files.writeString(dir.resolve(file), content);
        git.add().addFilepattern(file).call();
        return git.commit().setMessage(message).setSign(false).setAuthor("t", "t@example.org")
                .setCommitter("t", "t@example.org").call();
    }

    private RevCommit on(final String branch, final String file, final String content) throws Exception {
        git.checkout().setName(branch)
                .setCreateBranch(
                        !git.getRepository().getBranch().equals(branch) && git.getRepository().resolve(branch) == null)
                .setStartPoint(start).call();
        return commit(file, content, file + " on " + branch);
    }

    private static String riders(final String time, final String riders) {
        return "{\"event\":1,\"riders\":" + riders + ",\"fetchedAt\":\"" + time + "\"}";
    }

    private String contentAt(final ObjectId commit, final String file) throws Exception {
        try (org.eclipse.jgit.revwalk.RevWalk walk = new org.eclipse.jgit.revwalk.RevWalk(git.getRepository());
                TreeWalk tree = TreeWalk.forPath(git.getRepository(), file, walk.parseCommit(commit).getTree())) {
            return tree == null ? null : new String(git.getRepository().open(tree.getObjectId(0)).getBytes());
        }
    }

    @Test
    void theNewerCopyWinsAndBothSidesMakeTheSameCommit() throws Exception {
        final RevCommit here = on("here", ".fnch.json", riders("2026-12-01T10:00:00Z", "[1,2]"));
        final RevCommit photo = commit("photo.jpg", "x", "photo");
        final RevCommit there = on("there", ".fnch.json", riders("2026-12-01T11:00:00Z", "[1,2,3]"));

        final ObjectId merged = ResultFileMerge.merge(git.getRepository(), photo, there).orElseThrow();
        final ObjectId other = ResultFileMerge.merge(git.getRepository(), there, photo).orElseThrow();

        assertEquals(merged, other, "the same commit whichever side merges");
        assertEquals(riders("2026-12-01T11:00:00Z", "[1,2,3]"), contentAt(merged, ".fnch.json"));
        assertEquals("x", contentAt(merged, "photo.jpg"));
        assertEquals("base", contentAt(merged, "base.txt"));
        assertTrue(here != null);
    }

    @Test
    void bothSidesChangingOtherFilesStayManual() throws Exception {
        final RevCommit here = on("here", ".fnch.json", riders("2026-12-01T10:00:00Z", "[1]"));
        final RevCommit photoHere = commit("a.jpg", "a", "a");
        final RevCommit there = on("there", ".fnch.json", riders("2026-12-01T11:00:00Z", "[2]"));
        final RevCommit photoThere = commit("b.jpg", "b", "b");

        assertEquals(Optional.empty(), ResultFileMerge.merge(git.getRepository(), photoHere, photoThere));
        assertTrue(here != null && there != null);
    }

    @Test
    void aFileWithoutATimeStaysManual() throws Exception {
        final RevCommit here = on("here", ".fnch.json", "not json");
        final RevCommit there = on("there", ".fnch.json", riders("2026-12-01T11:00:00Z", "[2]"));

        assertEquals(Optional.empty(), ResultFileMerge.merge(git.getRepository(), here, there));
    }

    @Test
    void otherFilesThatBothChangedDifferentlyStayManual() throws Exception {
        final RevCommit here = on("here", "base.txt", "here");
        final RevCommit there = on("there", "base.txt", "there");

        assertEquals(Optional.empty(), ResultFileMerge.merge(git.getRepository(), here, there));
    }

    @Test
    void theSameTimeIsDecidedByTheContentNotBySide() throws Exception {
        final RevCommit here = on("here", ".timescoring.json", riders("2026-12-01T10:00:00Z", "[1]"));
        final RevCommit there = on("there", ".timescoring.json", riders("2026-12-01T10:00:00Z", "[2]"));

        final ObjectId one = ResultFileMerge.merge(git.getRepository(), here, there).orElseThrow();
        final ObjectId two = ResultFileMerge.merge(git.getRepository(), there, here).orElseThrow();
        assertEquals(one, two);
    }

    private static final String ANNA = ".stars/11111111-1111-1111-1111-111111111111.json";
    private static final String BEAT = ".stars/22222222-2222-2222-2222-222222222222.json";
    private static final String A = "a".repeat(40);
    private static final String B = "b".repeat(40);
    private static final String C = "c".repeat(40);

    private static String stars(final String... ids) {
        return new String(StarFiles.format(List.of(ids)), StandardCharsets.UTF_8);
    }

    private RevCommit removeOn(final String branch, final String file) throws Exception {
        git.checkout().setName(branch).setCreateBranch(git.getRepository().resolve(branch) == null).setStartPoint(start)
                .call();
        git.rm().addFilepattern(file).call();
        return git.commit().setMessage("remove " + file).setSign(false).setAuthor("t", "t@example.org")
                .setCommitter("t", "t@example.org").call();
    }

    private void startWith(final String file, final String content) throws Exception {
        start = commit(file, content, "start");
    }

    private ObjectId mergedBothWays(final ObjectId one, final ObjectId two) throws Exception {
        final ObjectId merged = ResultFileMerge.merge(git.getRepository(), one, two).orElseThrow();
        assertEquals(merged, ResultFileMerge.merge(git.getRepository(), two, one).orElseThrow(),
                "the same commit whichever side merges");
        return merged;
    }

    @Test
    void starsOnOneSideAndAPhotoOnTheOtherAreMerged() throws Exception {
        final RevCommit here = on("here", ANNA, stars(A));
        final RevCommit there = on("there", "photo.jpg", "x");

        final ObjectId merged = mergedBothWays(here, there);
        assertEquals(stars(A), contentAt(merged, ANNA));
        assertEquals("x", contentAt(merged, "photo.jpg"));
    }

    @Test
    void theStarsOfOnePersonChangedOnBothSidesBecomeTheUnion() throws Exception {
        startWith(ANNA, stars(A));
        final RevCommit here = on("here", ANNA, stars(A, B));
        // the other side took A away and added C: in doubt the star is set
        final RevCommit there = on("there", ANNA, stars(C));

        assertEquals(stars(A, B, C), contentAt(mergedBothWays(here, there), ANNA));
    }

    @Test
    void aStarRemovedOnOneSideStaysRemoved() throws Exception {
        startWith(ANNA, stars(A, B));
        final RevCommit here = on("here", ANNA, stars(A));
        final RevCommit there = on("there", "photo.jpg", "x");

        assertEquals(stars(A), contentAt(mergedBothWays(here, there), ANNA));
    }

    @Test
    void theLastStarRemovedOnOneSideStaysRemoved() throws Exception {
        startWith(ANNA, stars(A));
        final RevCommit here = removeOn("here", ANNA);
        final RevCommit there = on("there", "photo.jpg", "x");

        assertNull(contentAt(mergedBothWays(here, there), ANNA));
    }

    @Test
    void starsDeletedOnOneSideAndChangedOnTheOtherKeepTheChange() throws Exception {
        startWith(ANNA, stars(A));
        final RevCommit here = removeOn("here", ANNA);
        final RevCommit there = on("there", ANNA, stars(A, B));

        assertEquals(stars(A, B), contentAt(mergedBothWays(here, there), ANNA));
    }

    @Test
    void starsOfTwoPersonsAndResultsAreMerged() throws Exception {
        on("here", ANNA, stars(A));
        final RevCommit here = commit(".fnch.json", riders("2026-12-01T10:00:00Z", "[1]"), "results here");
        on("there", BEAT, stars(B));
        final RevCommit there = commit(".fnch.json", riders("2026-12-01T11:00:00Z", "[2]"), "results there");

        final ObjectId merged = mergedBothWays(here, there);
        assertEquals(stars(A), contentAt(merged, ANNA));
        assertEquals(stars(B), contentAt(merged, BEAT));
        assertEquals(riders("2026-12-01T11:00:00Z", "[2]"), contentAt(merged, ".fnch.json"));
    }

    @Test
    void starsAndPhotosOnBothSidesStayManual() throws Exception {
        on("here", ANNA, stars(A));
        final RevCommit here = commit("a.jpg", "a", "a");
        on("there", ANNA, stars(B));
        final RevCommit there = commit("b.jpg", "b", "b");

        assertEquals(Optional.empty(), ResultFileMerge.merge(git.getRepository(), here, there));
    }

    @Test
    void aFileInTheStarDirectoryThatIsNoStarFileStaysManual() throws Exception {
        final RevCommit here = on("here", ".stars/notes.txt", "x");
        final RevCommit there = on("there", "photo.jpg", "x");
        // the side with photo.jpg changed a normal file, the other a file that is not mergeable either
        assertEquals(Optional.empty(), ResultFileMerge.merge(git.getRepository(), here, there));
    }
}
