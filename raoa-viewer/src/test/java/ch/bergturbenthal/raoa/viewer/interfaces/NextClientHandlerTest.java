package ch.bergturbenthal.raoa.viewer.interfaces;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.List;
import org.junit.jupiter.api.Test;
import org.springframework.core.io.ClassPathResource;
import org.springframework.mock.web.MockHttpServletRequest;
import org.springframework.mock.web.MockHttpServletResponse;
import org.springframework.mock.web.MockServletContext;
import org.springframework.web.context.support.StaticWebApplicationContext;
import org.springframework.web.servlet.HandlerMapping;
import org.springframework.web.servlet.resource.ResourceHttpRequestHandler;

/** The same handler as in NextClientConfig, on a real classpath location. */
class NextClientHandlerTest {
    private MockHttpServletResponse get(final String path) throws Exception {
        final ResourceHttpRequestHandler handler = new ResourceHttpRequestHandler();
        handler.setLocations(List.of(new ClassPathResource("resources/next/")));
        handler.setResourceResolvers(List.of(new NextClientResolver()));
        final StaticWebApplicationContext context = new StaticWebApplicationContext();
        context.setServletContext(new MockServletContext());
        handler.setApplicationContext(context);
        handler.afterPropertiesSet();
        final MockHttpServletRequest request = new MockHttpServletRequest("GET", "/next/" + path);
        request.setAttribute(HandlerMapping.PATH_WITHIN_HANDLER_MAPPING_ATTRIBUTE, path);
        final MockHttpServletResponse response = new MockHttpServletResponse();
        handler.handleRequest(request, response);
        return response;
    }

    @Test
    void clientAddressGetsTheIndex() throws Exception {
        final MockHttpServletResponse response = get("albums");
        assertEquals(200, response.getStatus());
        assertTrue(response.getContentAsString().contains("next"));
    }

    @Test
    void theIndexItselfIsServed() throws Exception {
        assertEquals(200, get("index.html").getStatus());
    }
}
