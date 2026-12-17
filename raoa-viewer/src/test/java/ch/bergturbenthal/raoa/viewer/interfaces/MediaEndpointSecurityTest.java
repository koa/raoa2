package ch.bergturbenthal.raoa.viewer.interfaces;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.mockito.ArgumentMatchers.any;
import static org.mockito.ArgumentMatchers.anyInt;
import static org.mockito.ArgumentMatchers.eq;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.when;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.asyncDispatch;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.get;

import ch.bergturbenthal.raoa.elastic.model.AuthenticationId;
import ch.bergturbenthal.raoa.elastic.model.PersonalUserData;
import ch.bergturbenthal.raoa.elastic.model.User;
import ch.bergturbenthal.raoa.elastic.service.impl.ElasticSearchDataViewService;
import ch.bergturbenthal.raoa.libs.service.AlbumList;
import ch.bergturbenthal.raoa.libs.service.ThumbnailFilenameService;
import ch.bergturbenthal.raoa.viewer.ResourceServerConfig;
import ch.bergturbenthal.raoa.viewer.properties.ViewerProperties;
import ch.bergturbenthal.raoa.viewer.service.AuthorizationManager;
import ch.bergturbenthal.raoa.viewer.service.impl.DefaultAuthorizationManager;
import ch.bergturbenthal.raoa.viewer.service.impl.MediaUrlSigner;
import com.nimbusds.jose.JOSEObjectType;
import com.nimbusds.jose.JWSAlgorithm;
import com.nimbusds.jose.JWSHeader;
import com.nimbusds.jose.crypto.RSASSASigner;
import com.nimbusds.jwt.JWTClaimsSet;
import com.nimbusds.jwt.SignedJWT;
import io.micrometer.core.instrument.MeterRegistry;
import io.micrometer.core.instrument.simple.SimpleMeterRegistry;
import jakarta.servlet.Filter;
import java.io.File;
import java.nio.file.Files;
import java.nio.charset.StandardCharsets;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.interfaces.RSAPrivateKey;
import java.security.interfaces.RSAPublicKey;
import java.time.Clock;
import java.time.Duration;
import java.time.Instant;
import java.util.Base64;
import java.util.Date;
import java.util.List;
import java.util.Set;
import java.util.UUID;
import jakarta.servlet.http.Cookie;
import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.context.annotation.Import;
import org.springframework.mock.web.MockServletContext;
import org.springframework.security.config.annotation.web.configuration.EnableWebSecurity;
import org.springframework.security.oauth2.jwt.JwtDecoder;
import org.springframework.security.oauth2.jwt.NimbusJwtDecoder;
import org.springframework.test.web.servlet.MockMvc;
import org.springframework.test.web.servlet.MvcResult;
import org.springframework.test.web.servlet.request.MockHttpServletRequestBuilder;
import org.springframework.test.web.servlet.setup.MockMvcBuilders;
import org.springframework.web.context.support.AnnotationConfigWebApplicationContext;
import org.springframework.web.servlet.config.annotation.EnableWebMvc;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

/**
 * Who gets a photo, a video preview, an original or the zip of an album? The real filter chain of
 * {@link ResourceServerConfig}, the real {@link DefaultAuthorizationManager} and the real {@link AlbumListController}
 * take part; only the index (Elasticsearch) and the files are replaced. The tokens are really signed (RSA), so a
 * forged, an expired and a foreign token are refused by the code that runs in production.
 * <p>
 * Rules that must hold:
 * <ul>
 * <li>without a valid login and without a signature nothing is delivered (401)</li>
 * <li>a valid login of a user that may not see the album gets 403, an unknown user 401</li>
 * <li>a link signature replaces the login for photos and video previews only, and an invalid one is never "forgiven"
 * because a valid login came along (403)</li>
 * <li>originals and the zip never accept a signature</li>
 * </ul>
 */
class MediaEndpointSecurityTest {
    private static final UUID ALBUM = UUID.fromString("c26d7c78-748b-4a9c-86ac-e80c954d5225");
    private static final UUID OTHER_ALBUM = UUID.fromString("0f033ead-8f87-4238-ac3d-75e9d2d06104");
    private static final String ENTRY = "e48d1b37ab2d467a4b32120df4650dcfd55d4e2b";
    private static final String OTHER_ENTRY = "4ef0ed8d6b88419741116848b950d441fa7a39b9";
    private static final String ISSUER = "https://accounts.google.com";
    private static final UUID USER_ID = UUID.fromString("54f5dccd-e149-41fb-a5b8-61cd7e46b009");
    private static final byte[] PHOTO = { 1, 2, 3, 4 };

    private static KeyPair trusted;
    private static KeyPair stranger;
    private static final ElasticSearchDataViewService INDEX = mock(ElasticSearchDataViewService.class);
    private static final ThumbnailFilenameService THUMBNAILS = mock(ThumbnailFilenameService.class);
    private static final AlbumList ALBUMS = mock(AlbumList.class);
    private static final MediaUrlSigner SIGNER = new MediaUrlSigner("test-secret", null, Duration.ofHours(1),
            Clock.systemUTC());
    private static AnnotationConfigWebApplicationContext context;
    private static MockMvc mvc;

    @TempDir
    static File dir;

    @Configuration
    @EnableWebMvc
    @EnableWebSecurity
    @Import(ResourceServerConfig.class)
    static class TestConfig {
        @Bean
        ElasticSearchDataViewService index() {
            return INDEX;
        }

        @Bean
        JwtDecoder jwtDecoder() {
            return NimbusJwtDecoder.withPublicKey((RSAPublicKey) trusted.getPublic()).build();
        }

        @Bean
        AuthorizationManager authorizationManager() {
            return new DefaultAuthorizationManager(INDEX);
        }

        @Bean
        AlbumListController albumListController(final AuthorizationManager authorizationManager) {
            return new AlbumListController(ALBUMS, new ViewerProperties(), THUMBNAILS, authorizationManager, SIGNER,
                    (MeterRegistry) new SimpleMeterRegistry());
        }
    }

    @BeforeAll
    static void startContext() throws Exception {
        final KeyPairGenerator generator = KeyPairGenerator.getInstance("RSA");
        generator.initialize(2048);
        trusted = generator.generateKeyPair();
        stranger = generator.generateKeyPair();
        final File file = new File(dir, "t.bin");
        Files.write(file.toPath(), PHOTO);
        when(THUMBNAILS.findThumbnailOf(any(), any(), anyInt())).thenReturn(file);
        when(THUMBNAILS.findVideoThumbnailOf(any(), any(), anyInt())).thenReturn(file);
        context = new AnnotationConfigWebApplicationContext();
        context.setServletContext(new MockServletContext());
        context.register(TestConfig.class);
        context.refresh();
        mvc = MockMvcBuilders.webAppContextSetup(context)
                .addFilters(context.getBean("springSecurityFilterChain", Filter.class)).build();
    }

    @AfterAll
    static void stopContext() {
        context.close();
    }

    @BeforeEach
    void resetIndex() {
        org.mockito.Mockito.reset(INDEX);
        when(INDEX.findUserForAuthentication(any())).thenReturn(Flux.empty());
        when(INDEX.findAndValidateTemporaryPassword(any(), any())).thenReturn(Mono.empty());
        // an album that the user may not see through the user's own list is looked up in the index and in the groups
        when(INDEX.readAlbum(any())).thenReturn(Mono.empty());
        when(INDEX.findGroupById(any())).thenReturn(Mono.empty());
        // the original and the zip ask for the album before they ask who is asking
        when(ALBUMS.getAlbum(any())).thenReturn(Mono.empty());
    }

    // ---------------------------------------------------------------------------------------------- helpers

    private static User user(final Set<UUID> visibleAlbums, final boolean superuser) {
        return User.builder().id(USER_ID)
                .userData(PersonalUserData.builder().name("Test").email("test@example.org").build())
                .visibleAlbums(visibleAlbums).groupMembership(Set.of()).authentications(Set.of()).superuser(superuser)
                .build();
    }

    /** The index knows the user of {@link #token} (subject "sub-1" at the issuer). */
    private static void indexKnows(final User user) {
        when(INDEX.findUserForAuthentication(
                eq(AuthenticationId.builder().authority("accounts.google.com").id("sub-1").build())))
                        .thenReturn(Flux.just(user));
    }

    private static String token(final KeyPair signWith, final Date expiry) throws Exception {
        final JWTClaimsSet.Builder claims = new JWTClaimsSet.Builder().issuer(ISSUER).subject("sub-1")
                .issueTime(new Date(System.currentTimeMillis() - 60_000)).claim("email", "test@example.org");
        if (expiry != null)
            claims.expirationTime(expiry);
        final SignedJWT jwt = new SignedJWT(new JWSHeader.Builder(JWSAlgorithm.RS256).type(JOSEObjectType.JWT).build(),
                claims.build());
        jwt.sign(new RSASSASigner((RSAPrivateKey) signWith.getPrivate()));
        return jwt.serialize();
    }

    private static String validToken() throws Exception {
        return token(trusted, new Date(System.currentTimeMillis() + 3_600_000));
    }

    private static int status(final MockHttpServletRequestBuilder request) throws Exception {
        return result(request).getResponse().getStatus();
    }

    private static MvcResult result(final MockHttpServletRequestBuilder request) throws Exception {
        MvcResult result = mvc.perform(request).andReturn();
        // the controllers answer with a Mono: the answer comes with the async dispatch
        if (result.getRequest().isAsyncStarted())
            result = mvc.perform(asyncDispatch(result)).andReturn();
        return result;
    }

    private static MockHttpServletRequestBuilder photo(final String query) {
        return get("/rest/album/" + ALBUM + "/" + ENTRY + "/thumbnail" + query);
    }

    private static MockHttpServletRequestBuilder video(final String query) {
        return get("/rest/album/" + ALBUM + "/" + ENTRY + "/videothumbnail" + query);
    }

    private static String signed(final UUID album, final String entry, final String kind, final int maxLength) {
        final MediaUrlSigner.Signature s = SIGNER.sign(album, entry, kind, maxLength);
        return "?maxLength=" + maxLength + "&exp=" + s.expiry() + "&sig=" + s.signature();
    }

    // ------------------------------------------------------------------------------- without a signature

    @Test
    void withoutAnyLoginNothingIsDelivered() throws Exception {
        assertEquals(401, status(photo("")));
        assertEquals(401, status(video("")));
        assertEquals(401, status(get("/rest/album/" + ALBUM + "/" + ENTRY + "/original")));
        assertEquals(401, status(get("/rest/album-zip/" + ALBUM)));
    }

    @Test
    void aTokenThatTheDecoderRefusesIsNoLogin() throws Exception {
        for (final String bad : List.of("abc.def.ghi", "not-a-jwt",
                // signed with another key
                token(stranger, new Date(System.currentTimeMillis() + 3_600_000)),
                // signature cut off
                validToken().substring(0, validToken().lastIndexOf('.') + 1) + "AAAA")) {
            assertEquals(401, status(photo("").header("Authorization", "Bearer " + bad)), bad);
        }
    }

    @Test
    void anExpiredTokenOrOneWithoutExpiryIsNoLogin() throws Exception {
        indexKnows(user(Set.of(ALBUM), false));
        assertEquals(401, status(photo("").header("Authorization",
                "Bearer " + token(trusted, new Date(System.currentTimeMillis() - 60_000)))));
        assertEquals(401, status(photo("").header("Authorization", "Bearer " + token(trusted, null))));
    }

    @Test
    void aValidTokenOfAnUnknownUserGetsNothing() throws Exception {
        // the index has no user for this login
        assertEquals(401, status(photo("").header("Authorization", "Bearer " + validToken())));
    }

    @Test
    void aValidUserWithoutTheAlbumIsForbidden() throws Exception {
        indexKnows(user(Set.of(OTHER_ALBUM), false));
        final String auth = "Bearer " + validToken();
        assertEquals(403, status(photo("").header("Authorization", auth)));
        assertEquals(403, status(video("").header("Authorization", auth)));
        assertEquals(403,
                status(get("/rest/album/" + ALBUM + "/" + ENTRY + "/original").header("Authorization", auth)));
    }

    @Test
    void aValidUserWithTheAlbumGetsThePhotoAndThePreview() throws Exception {
        indexKnows(user(Set.of(ALBUM), false));
        final MvcResult photo = result(photo("").header("Authorization", "Bearer " + validToken()));
        assertEquals(200, photo.getResponse().getStatus());
        assertArrayEquals(PHOTO, photo.getResponse().getContentAsByteArray());
        assertEquals(200, status(video("").header("Authorization", "Bearer " + validToken())));
    }

    @Test
    void theTokenMayComeInTheCookieToo() throws Exception {
        indexKnows(user(Set.of(ALBUM), false));
        assertEquals(200, status(photo("").cookie(new Cookie("access_token", validToken()))));
        assertEquals(401, status(photo("").cookie(
                new Cookie("access_token", token(stranger, new Date(System.currentTimeMillis() + 3_600_000))))));
    }

    @Test
    void aSuperuserSeesEveryAlbum() throws Exception {
        indexKnows(user(Set.of(), true));
        assertEquals(200, status(photo("").header("Authorization", "Bearer " + validToken())));
    }

    @Test
    void aTemporaryPasswordWorksAndAWrongOneDoesNot() throws Exception {
        when(INDEX.findAndValidateTemporaryPassword(USER_ID, "secret"))
                .thenReturn(Mono.just(user(Set.of(ALBUM), false)));
        final String ok = "Basic "
                + Base64.getEncoder().encodeToString((USER_ID + ":secret").getBytes(StandardCharsets.UTF_8));
        final String wrong = "Basic "
                + Base64.getEncoder().encodeToString((USER_ID + ":other").getBytes(StandardCharsets.UTF_8));
        assertEquals(200, status(photo("").header("Authorization", ok)));
        assertEquals(401, status(photo("").header("Authorization", wrong)));
    }

    // --------------------------------------------------------------------------------- with a signature

    @Test
    void aValidSignatureDeliversWithoutLogin() throws Exception {
        assertEquals(200, status(photo(signed(ALBUM, ENTRY, AlbumListController.IMAGE_LINK_KIND, 1600))));
        assertEquals(200, status(video(signed(ALBUM, ENTRY, AlbumListController.VIDEO_LINK_KIND, 1600))));
    }

    @Test
    void aSignatureIsBoundToAlbumEntryKindAndSize() throws Exception {
        // the link of another entry, another album, a video link on a photo, another size
        assertEquals(403, status(photo(signed(ALBUM, OTHER_ENTRY, AlbumListController.IMAGE_LINK_KIND, 1600))));
        assertEquals(403, status(photo(signed(OTHER_ALBUM, ENTRY, AlbumListController.IMAGE_LINK_KIND, 1600))));
        assertEquals(403, status(photo(signed(ALBUM, ENTRY, AlbumListController.VIDEO_LINK_KIND, 1600))));
        assertEquals(403, status(video(signed(ALBUM, ENTRY, AlbumListController.IMAGE_LINK_KIND, 1600))));
        final MediaUrlSigner.Signature s = SIGNER.sign(ALBUM, ENTRY, AlbumListController.IMAGE_LINK_KIND, 200);
        assertEquals(403, status(photo("?maxLength=3200&exp=" + s.expiry() + "&sig=" + s.signature())));
    }

    @Test
    void anExpiredOrTamperedSignatureIsRefused() throws Exception {
        final Clock longAgo = Clock.fixed(Instant.now().minus(Duration.ofDays(2)), java.time.ZoneOffset.UTC);
        final MediaUrlSigner.Signature old = new MediaUrlSigner("test-secret", null, Duration.ofHours(1), longAgo)
                .sign(ALBUM, ENTRY, AlbumListController.IMAGE_LINK_KIND, 1600);
        assertEquals(403, status(photo("?maxLength=1600&exp=" + old.expiry() + "&sig=" + old.signature())));
        final MediaUrlSigner.Signature s = SIGNER.sign(ALBUM, ENTRY, AlbumListController.IMAGE_LINK_KIND, 1600);
        // a longer validity with the old signature
        assertEquals(403, status(photo("?maxLength=1600&exp=" + (s.expiry() + 86_400) + "&sig=" + s.signature())));
        assertEquals(403, status(photo("?maxLength=1600&exp=" + s.expiry() + "&sig=" + s.signature() + "x")));
        // signed with another secret
        final MediaUrlSigner.Signature foreign = new MediaUrlSigner("other-secret", null, Duration.ofHours(1),
                Clock.systemUTC()).sign(ALBUM, ENTRY, AlbumListController.IMAGE_LINK_KIND, 1600);
        assertEquals(403, status(photo("?maxLength=1600&exp=" + foreign.expiry() + "&sig=" + foreign.signature())));
    }

    @Test
    void halfASignatureIsRefused() throws Exception {
        assertEquals(403, status(photo("?exp=9999999999")));
        assertEquals(403, status(photo("?sig=abc")));
        assertEquals(403, status(video("?exp=9999999999")));
        assertEquals(403, status(video("?sig=abc")));
    }

    @Test
    void aValidLoginDoesNotMakeABadSignatureGood() throws Exception {
        indexKnows(user(Set.of(ALBUM), false));
        assertEquals(403, status(
                photo("?maxLength=1600&exp=9999999999&sig=abc").header("Authorization", "Bearer " + validToken())));
    }

    @Test
    void originalsAndTheZipDoNotTakeASignature() throws Exception {
        final MediaUrlSigner.Signature s = SIGNER.sign(ALBUM, ENTRY, AlbumListController.IMAGE_LINK_KIND, 1600);
        final String query = "?maxLength=1600&exp=" + s.expiry() + "&sig=" + s.signature();
        assertEquals(401, status(get("/rest/album/" + ALBUM + "/" + ENTRY + "/original" + query)));
        assertEquals(401, status(get("/rest/album-zip/" + ALBUM + query)));
    }
}
