package ch.bergturbenthal.raoa.viewer.interfaces;

import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.GitAccess;
import ch.bergturbenthal.raoa.viewer.service.AuthorizationManager;
import jakarta.servlet.http.HttpServletRequest;
import lombok.extern.slf4j.Slf4j;
import org.eclipse.jgit.lib.PersonIdent;
import org.eclipse.jgit.lib.Repository;
import org.eclipse.jgit.errors.RepositoryNotFoundException;
import org.eclipse.jgit.transport.ReceivePack;
import org.eclipse.jgit.transport.resolver.ReceivePackFactory;
import org.eclipse.jgit.transport.resolver.RepositoryResolver;
import org.eclipse.jgit.transport.resolver.ServiceNotAuthorizedException;
import org.eclipse.jgit.transport.resolver.ServiceNotEnabledException;
import org.springframework.security.authentication.UsernamePasswordAuthenticationToken;
import org.springframework.stereotype.Service;
import reactor.core.publisher.Mono;
import reactor.util.function.Tuple2;
import reactor.util.function.Tuples;

import java.time.Duration;
import java.util.Collections;
import java.util.Map;
import java.util.UUID;
import java.util.WeakHashMap;

@Slf4j
@Service
public class HttpRepositoryResolver
        implements RepositoryResolver<HttpServletRequest>, ReceivePackFactory<HttpServletRequest> {
    private final Map<Repository, UUID> reverseMap = Collections.synchronizedMap(new WeakHashMap<>());
    private final AlbumList albumList;
    private final AuthorizationManager authorizationManager;

    public HttpRepositoryResolver(final AlbumList albumList, final AuthorizationManager authorizationManager) {
        this.albumList = albumList;
        this.authorizationManager = authorizationManager;
    }

    private static ReceivePack createFor(final Repository db, final String user, String email) {
        final ReceivePack rp = new ReceivePack(db);
        // the repositories are the only copy of the data: no deleting of refs, no rewriting of the history
        rp.setAllowDeletes(false);
        rp.setAllowNonFastForwards(false);
        rp.setRefLogIdent(new PersonIdent(user, email));
        return rp;
    }

    @Override
    public Repository open(final HttpServletRequest req, final String name)
            throws ServiceNotAuthorizedException, RepositoryNotFoundException {
        final User user = extractUser(req);
        if (user == null) {
            throw new ServiceNotAuthorizedException("Invalid user / password");
        }

        final UUID albumId;
        try {
            albumId = UUID.fromString(name);
        } catch (IllegalArgumentException e) {
            throw new RepositoryNotFoundException(name);
        }

        // not found rather than forbidden, so albums of other users stay invisible
        if (!Boolean.TRUE.equals(
                authorizationManager.canUserAccessToAlbum(albumId, Mono.just(user)).block(Duration.ofSeconds(30))))
            throw new RepositoryNotFoundException(name);

        final Repository repository = albumList.getAlbum(albumId).flatMap(GitAccess::getRepository)
                .block(Duration.ofSeconds(10));
        if (repository == null)
            throw new RepositoryNotFoundException(name);
        reverseMap.put(repository, albumId);
        return repository;
    }

    private User extractUser(final HttpServletRequest req) {
        if (req.getUserPrincipal() instanceof UsernamePasswordAuthenticationToken token
                && token.getDetails() instanceof User user)
            return user;
        return null;
    }

    @Override
    public ReceivePack create(HttpServletRequest req, Repository db)
            throws ServiceNotAuthorizedException, ServiceNotEnabledException {
        if (!reverseMap.containsKey(db)) {
            log.info("Repository not cached {}", db.getDirectory());
            for (final Tuple2<UUID, Repository> entry : albumList.listAlbums()
                    .flatMap(a -> a.getAccess().getRepository().map(repo -> Tuples.of(a.getAlbumId(), repo)))
                    .toIterable()) {
                reverseMap.put(entry.getT2(), entry.getT1());
            }
        }
        final UUID albumId = reverseMap.get(db);
        if (albumId == null) {
            log.error("No album found for {}", db);
            throw new ServiceNotEnabledException("Repository not found");
        }

        final User user = extractUser(req);

        if (user != null && authorizationManager.canUserModifyAlbum(Mono.just(user), albumId).defaultIfEmpty(false)
                .block(Duration.ofSeconds(30)))
            return createFor(db, user.getUserData().getName(), user.getUserData().getEmail());
        throw new ServiceNotAuthorizedException();
    }
}
