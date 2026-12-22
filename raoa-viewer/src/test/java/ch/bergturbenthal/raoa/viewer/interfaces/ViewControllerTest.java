package ch.bergturbenthal.raoa.viewer.interfaces;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import ch.bergturbenthal.raoa.viewer.properties.ViewerProperties;
import org.junit.jupiter.api.Test;

class ViewControllerTest {
    private static ViewController controller(final boolean newUi) {
        final ViewerProperties properties = new ViewerProperties();
        properties.setNewUi(newUi);
        return new ViewController(properties);
    }

    @Test
    void theClassicPagesAreAlwaysTheClassicIndex() {
        assertEquals("forward:/index.html", controller(false).index());
        assertEquals("forward:/index.html", controller(true).index());
    }

    @Test
    void nextNeedsTheSlash() {
        assertEquals("redirect:/next/", controller(false).next());
    }

    @Test
    void nextRootForwardsToTheIndex() {
        assertEquals("forward:/next/index.html", controller(false).nextRoot());
    }

    @Test
    void defaultUiFollowsTheProperty() {
        assertEquals("window.raoaDefaultUi = \"classic\";\n", controller(false).defaultUi().getBody());
        assertEquals("window.raoaDefaultUi = \"next\";\n", controller(true).defaultUi().getBody());
    }

    @Test
    void newClientIsTheDefault() {
        assertTrue(new ViewerProperties().isNewUi());
    }
}
