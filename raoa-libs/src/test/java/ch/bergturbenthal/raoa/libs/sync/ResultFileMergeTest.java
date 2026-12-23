package ch.bergturbenthal.raoa.libs.sync;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Comparator;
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
}
