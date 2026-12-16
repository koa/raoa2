package ch.bergturbenthal.raoa.viewer;

import java.util.Map;
import lombok.extern.slf4j.Slf4j;
import org.springframework.graphql.server.WebGraphQlInterceptor;
import org.springframework.graphql.server.WebGraphQlRequest;
import org.springframework.graphql.server.WebGraphQlResponse;
import org.springframework.graphql.server.WebSocketGraphQlInterceptor;
import org.springframework.graphql.server.WebSocketGraphQlRequest;
import org.springframework.graphql.server.WebSocketSessionInfo;
import org.springframework.security.core.Authentication;
import org.springframework.security.core.context.SecurityContext;
import org.springframework.security.core.context.SecurityContextImpl;
import org.springframework.security.oauth2.jwt.Jwt;
import org.springframework.security.oauth2.jwt.JwtDecoder;
import org.springframework.security.oauth2.server.resource.authentication.JwtAuthenticationConverter;
import org.springframework.stereotype.Component;
import reactor.core.publisher.Mono;

/**
 * A browser cannot send an authorization header with a websocket, so the clients put the token into the parameters of
 * the connection (<code>Token</code>). The token is checked like the one of a http request and the subscriptions of the
 * connection run as that user.
 */
@Slf4j
@Component
public class WebSocketAuthInterceptor implements WebSocketGraphQlInterceptor {
    static final String ATTRIBUTE = WebSocketAuthInterceptor.class.getName() + ".authentication";
    private final JwtDecoder jwtDecoder;
    private final JwtAuthenticationConverter converter = new JwtAuthenticationConverter();

    public WebSocketAuthInterceptor(final JwtDecoder jwtDecoder) {
        this.jwtDecoder = jwtDecoder;
    }

    @Override
    public Mono<Object> handleConnectionInitialization(final WebSocketSessionInfo sessionInfo,
            final Map<String, Object> payload) {
        final Object token = payload == null ? null : payload.get("Token");
        if (token instanceof String tokenString && !tokenString.isBlank()) {
            try {
                final Jwt jwt = jwtDecoder.decode(tokenString);
                sessionInfo.getAttributes().put(ATTRIBUTE, converter.convert(jwt));
            } catch (RuntimeException e) {
                log.warn("Token of a websocket refused: {}", e.getMessage());
            }
        }
        return Mono.empty();
    }

    @Override
    public Mono<WebGraphQlResponse> intercept(final WebGraphQlRequest request,
            final WebGraphQlInterceptor.Chain chain) {
        if (!(request instanceof WebSocketGraphQlRequest socketRequest)) {
            return chain.next(request);
        }
        final Object authentication = socketRequest.getSessionInfo().getAttributes().get(ATTRIBUTE);
        if (!(authentication instanceof Authentication auth)) {
            return chain.next(request);
        }
        final SecurityContext context = new SecurityContextImpl(auth);
        // the key of the accessor of Spring Security for the context propagation of Reactor
        return chain.next(request).contextWrite(reactor -> reactor.put(SecurityContext.class.getName(), context));
    }
}
