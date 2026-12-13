package ch.bergturbenthal.raoa.viewer;

import ch.bergturbenthal.raoa.viewer.interfaces.NextClientResolver;
import org.springframework.context.annotation.Configuration;
import org.springframework.http.CacheControl;
import org.springframework.web.servlet.config.annotation.ResourceHandlerRegistry;
import org.springframework.web.servlet.config.annotation.WebMvcConfigurer;

/** The new client (module raoa-viewer-client-rust) lives under /next/, next to the classic one at /. */
@Configuration
public class NextClientConfig implements WebMvcConfigurer {
    @Override
    public void addResourceHandlers(final ResourceHandlerRegistry registry) {
        registry.addResourceHandler("/next/**").addResourceLocations("classpath:/resources/next/")
                .setCacheControl(CacheControl.noCache()).resourceChain(false).addResolver(new NextClientResolver());
    }
}
