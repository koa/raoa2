package ch.bergturbenthal.raoa.viewer.interfaces;

import java.io.IOException;
import org.springframework.core.io.Resource;
import org.springframework.web.servlet.resource.PathResourceResolver;

/**
 * Serves the new client (resources/next of the classpath) under {@code /next/}: files as they are, and its
 * {@code index.html} for every other address without a file extension, because the client routes in the browser
 * ({@code /next/albums/42/entry/7}). A missing file ({@code /next/missing.wasm}) stays a 404.
 */
public class NextClientResolver extends PathResourceResolver {
    static final String INDEX = "index.html";

    @Override
    protected Resource getResource(final String resourcePath, final Resource location) throws IOException {
        if (resourcePath.isEmpty() || resourcePath.endsWith("/"))
            return indexOf(location);
        final Resource requested = location.createRelative(resourcePath);
        if (requested.exists() && requested.isReadable())
            return requested;
        final String lastSegment = resourcePath.substring(resourcePath.lastIndexOf('/') + 1);
        if (lastSegment.contains("."))
            return null;
        return indexOf(location);
    }

    private static Resource indexOf(final Resource location) throws IOException {
        final Resource index = location.createRelative(INDEX);
        return index.exists() && index.isReadable() ? index : null;
    }
}
