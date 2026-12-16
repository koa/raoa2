package ch.bergturbenthal.raoa.viewer;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.when;

import java.time.Instant;
import java.util.HashMap;
import java.util.Map;
import org.junit.jupiter.api.Test;
import org.springframework.graphql.server.WebSocketSessionInfo;
import org.springframework.security.core.Authentication;
import org.springframework.security.oauth2.jwt.Jwt;
import org.springframework.security.oauth2.jwt.JwtDecoder;
import org.springframework.security.oauth2.jwt.BadJwtException;

class WebSocketAuthInterceptorTest {
    @Test
    void validTokenOfTheConnectionBecomesTheAuthentication() {
        final JwtDecoder decoder = token -> Jwt.withTokenValue(token).header("alg", "none").subject("user-1")
                .issuedAt(Instant.now()).expiresAt(Instant.now().plusSeconds(60)).build();
        final WebSocketSessionInfo session = mock(WebSocketSessionInfo.class);
        final Map<String, Object> attributes = new HashMap<>();
        when(session.getAttributes()).thenReturn(attributes);
        new WebSocketAuthInterceptor(decoder).handleConnectionInitialization(session, Map.of("Token", "abc")).block();
        final Authentication authentication = (Authentication) attributes.get(WebSocketAuthInterceptor.ATTRIBUTE);
        assertEquals("user-1", authentication.getName());
    }

    @Test
    void refusedOrMissingTokenLeavesTheConnectionAnonymous() {
        final JwtDecoder decoder = token -> {
            throw new BadJwtException("no");
        };
        final WebSocketSessionInfo session = mock(WebSocketSessionInfo.class);
        final Map<String, Object> attributes = new HashMap<>();
        when(session.getAttributes()).thenReturn(attributes);
        final WebSocketAuthInterceptor interceptor = new WebSocketAuthInterceptor(decoder);
        interceptor.handleConnectionInitialization(session, Map.of("Token", "bad")).block();
        interceptor.handleConnectionInitialization(session, Map.of()).block();
        assertFalse(attributes.containsKey(WebSocketAuthInterceptor.ATTRIBUTE));
    }
}
