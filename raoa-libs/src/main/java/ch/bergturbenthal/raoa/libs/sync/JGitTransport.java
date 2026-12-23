package ch.bergturbenthal.raoa.libs.sync;

import java.io.IOException;
import java.util.UUID;
import org.eclipse.jgit.api.Git;

import org.eclipse.jgit.api.errors.GitAPIException;
import org.eclipse.jgit.lib.Repository;
import org.eclipse.jgit.transport.RefSpec;
import org.eclipse.jgit.transport.TagOpt;
import org.eclipse.jgit.transport.UsernamePasswordCredentialsProvider;

/** Fetches from the git servlet ({@code <base>/git/<album id>}) of a paired instance, logged in as the pairing. */
public class JGitTransport implements AlbumSynchronizer.Transport {
    private final String baseUrl;
    private final UUID peerId;
    private final String token;

    public JGitTransport(final String baseUrl, final UUID peerId, final String token) {
        this.baseUrl = baseUrl.endsWith("/") ? baseUrl.substring(0, baseUrl.length() - 1) : baseUrl;
        this.peerId = peerId;
        this.token = token;
    }

    @Override
    public void fetch(final Repository target, final UUID albumId, final String trackingRef) throws IOException {
        try (Git git = new Git(target)) {
            git.fetch().setRemote(baseUrl + "/git/" + albumId)
                    .setCredentialsProvider(new UsernamePasswordCredentialsProvider(peerId.toString(), token))
                    .setRefSpecs(new RefSpec("+refs/heads/master:" + trackingRef)).setTagOpt(TagOpt.NO_TAGS).call();
        } catch (GitAPIException e) {
            throw new IOException(e.getMessage(), e);
        }
    }
}
