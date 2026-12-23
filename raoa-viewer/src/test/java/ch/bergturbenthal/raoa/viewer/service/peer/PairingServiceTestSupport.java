package ch.bergturbenthal.raoa.viewer.service.peer;

import java.nio.charset.StandardCharsets;
import java.util.Base64;

class PairingServiceTestSupport {
    /** The same code with another secret. */
    static String withSecret(final String code, final String secret) {
        final String decoded = new String(Base64.getUrlDecoder().decode(code.substring("raoa-pair:".length())),
                StandardCharsets.UTF_8);
        final String baseUrl = decoded.substring(0, decoded.indexOf('\n'));
        return "raoa-pair:" + Base64.getUrlEncoder().withoutPadding()
                .encodeToString((baseUrl + "\n" + secret).getBytes(StandardCharsets.UTF_8));
    }
}
