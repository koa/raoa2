package ch.bergturbenthal.raoa.viewer;

import ch.bergturbenthal.raoa.elastic.service.PeerService;
import ch.bergturbenthal.raoa.elastic.service.impl.ElasticSearchDataViewService;
import com.nimbusds.jwt.JWT;
import com.nimbusds.jwt.JWTClaimsSet;
import com.nimbusds.jwt.JWTParser;
import jakarta.servlet.http.Cookie;
import lombok.extern.slf4j.Slf4j;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.http.HttpMethod;
import reactor.core.publisher.Mono;
import org.springframework.security.authentication.BadCredentialsException;
import org.springframework.security.authentication.UsernamePasswordAuthenticationToken;
import org.springframework.security.config.Customizer;
import org.springframework.security.config.annotation.web.builders.HttpSecurity;
import org.springframework.security.config.annotation.web.configuration.EnableWebSecurity;
import org.springframework.security.config.http.SessionCreationPolicy;
import org.springframework.security.core.Authentication;
import org.springframework.security.core.GrantedAuthority;
import org.springframework.security.core.authority.SimpleGrantedAuthority;
import org.springframework.security.oauth2.server.resource.web.DefaultBearerTokenResolver;
import org.springframework.security.web.SecurityFilterChain;
import org.springframework.security.web.authentication.www.BasicAuthenticationFilter;
import org.springframework.web.cors.CorsConfiguration;
import org.springframework.web.cors.CorsConfigurationSource;
import org.springframework.web.cors.UrlBasedCorsConfigurationSource;

import java.text.ParseException;
import java.time.Duration;
import java.time.Instant;
import java.util.Arrays;
import java.util.Collection;
import java.util.Collections;
import java.util.Date;
import java.util.Optional;
import java.util.UUID;

@Slf4j
@Configuration
@EnableWebSecurity
public class ResourceServerConfig {

    private final ElasticSearchDataViewService elasticSearchDataViewService;
    private final PeerService peerService;

    public ResourceServerConfig(final ElasticSearchDataViewService elasticSearchDataViewService,
            final PeerService peerService) {
        this.elasticSearchDataViewService = elasticSearchDataViewService;
        this.peerService = peerService;
    }

    @Bean
    SecurityFilterChain webOAuth2FilterChain(final HttpSecurity httpSecurity) throws Exception {
        final DefaultBearerTokenResolver defaultBearerTokenResolver = new DefaultBearerTokenResolver();
        return httpSecurity.cors(cors -> cors.configurationSource(corsConfigurationSource()))
                // the zip of the originals is posted by a form without a login: the ticket in its body is the proof
                // (and unknown to a
                // foreign page), so a csrf token would add nothing; the code of a pairing is posted by another
                // instance, its secret is the proof; the same for the news of a paired instance (basic login of the
                // pairing)
                .csrf(csrf -> csrf.ignoringRequestMatchers("/git/**", "/rest/album-download/**", "/rest/pairing/redeem",
                        "/rest/peer/changed"))
                .sessionManagement(session -> session.sessionCreationPolicy(SessionCreationPolicy.STATELESS))
                .oauth2ResourceServer(
                        resourceServer -> resourceServer.jwt(Customizer.withDefaults()).bearerTokenResolver(request -> {
                            // log.info("Stacktrace", new Throwable());
                            final Optional<String> s = Optional.ofNullable(request.getCookies())
                                    .flatMap(cookies -> Arrays.stream(cookies)
                                            .filter(cookie -> "access_token".equals(cookie.getName()))
                                            .map(Cookie::getValue).findAny());
                            final String token = s.orElseGet(() -> defaultBearerTokenResolver.resolve(request));
                            if (token == null)
                                return null;
                            try {
                                final JWT jwt = JWTParser.parse(token);
                                final JWTClaimsSet jwtClaimsSet = jwt.getJWTClaimsSet();
                                final Date expirationTime = jwtClaimsSet.getExpirationTime();
                                if (expirationTime == null || expirationTime.toInstant().isBefore(Instant.now()))
                                    return null;
                            } catch (ParseException e) {
                                log.warn("Invalid token", e);
                                return null;
                            }
                            return token;
                        }))
                .addFilter(new BasicAuthenticationFilter(authentication -> {
                    if (authentication instanceof UsernamePasswordAuthenticationToken) {
                        final UUID userId;
                        try {
                            userId = UUID.fromString(authentication.getName());
                        } catch (IllegalArgumentException e) {
                            throw new BadCredentialsException("Username is not a user id");
                        }
                        String password = (String) authentication.getCredentials();

                        // a user with a temporary password, or another instance (the id is the one of the pairing)
                        return elasticSearchDataViewService.findAndValidateTemporaryPassword(userId, password)
                                .switchIfEmpty(Mono.defer(() -> peerService.authenticate(userId, password)))
                                .<Authentication> map(user -> {
                                    final Collection<? extends GrantedAuthority> authorities = Collections
                                            .singletonList(new SimpleGrantedAuthority(
                                                    user.isSuperuser() ? "SUPERUSER" : "USER"));
                                    UsernamePasswordAuthenticationToken result = new UsernamePasswordAuthenticationToken(
                                            authentication.getPrincipal(), authentication.getCredentials(),
                                            authorities);
                                    result.setDetails(user);
                                    return result;
                                }).blockOptional(Duration.ofSeconds(10))
                                .orElseThrow(() -> new BadCredentialsException("Invalid user id or password"));
                    }

                    return authentication;
                })).build();
    }

    @Bean
    CorsConfigurationSource corsConfigurationSource() {
        log.info("Allow Access from localhost:4200");
        UrlBasedCorsConfigurationSource source = new UrlBasedCorsConfigurationSource();
        CorsConfiguration corsConfiguration = new CorsConfiguration();
        corsConfiguration.addAllowedOrigin("http://localhost:4200");
        corsConfiguration.setAllowedMethods(Arrays.asList(HttpMethod.GET.name(), HttpMethod.HEAD.name(),
                HttpMethod.POST.name(), HttpMethod.PUT.name(), HttpMethod.DELETE.name()));
        corsConfiguration.setMaxAge(1800L);
        // The photos and videos with a signed link are loaded by a device from another origin (the receiver of a
        // Chromecast). The link carries the proof of access, no cookie or header is involved: any origin may read them.
        // The more specific paths have to be registered before "/**".
        final CorsConfiguration signedMedia = new CorsConfiguration();
        signedMedia.addAllowedOriginPattern("*");
        signedMedia.setAllowedMethods(Arrays.asList(HttpMethod.GET.name(), HttpMethod.HEAD.name()));
        signedMedia.setAllowedHeaders(Collections.singletonList("*"));
        signedMedia.setExposedHeaders(Arrays.asList("Content-Length", "Content-Range", "Accept-Ranges"));
        signedMedia.setAllowCredentials(false);
        signedMedia.setMaxAge(1800L);
        source.registerCorsConfiguration("/rest/album/*/*/thumbnail", signedMedia);
        source.registerCorsConfiguration("/rest/album/*/*/videothumbnail", signedMedia);
        source.registerCorsConfiguration("/**", corsConfiguration); // you restrict your path here
        return source;
    }
}
