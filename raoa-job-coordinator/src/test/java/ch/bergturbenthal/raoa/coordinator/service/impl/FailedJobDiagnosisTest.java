package ch.bergturbenthal.raoa.coordinator.service.impl;

import static org.junit.jupiter.api.Assertions.assertTrue;

import com.sun.net.httpserver.HttpServer;
import io.fabric8.kubernetes.client.ConfigBuilder;
import io.fabric8.kubernetes.client.KubernetesClient;
import io.fabric8.kubernetes.client.KubernetesClientBuilder;
import java.net.InetSocketAddress;
import java.net.URLDecoder;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

/**
 * The diagnosis of a failed job against an api server (a local http server that answers like Kubernetes): it reads the
 * pods of the job, the log of the previous run of the container (the failed one, with {@code restartPolicy: OnFailure})
 * and the events of the pod.
 */
class FailedJobDiagnosisTest {
    private static final String POD = """
            {"kind":"PodList","apiVersion":"v1","metadata":{},"items":[{"metadata":{"name":"raoa-job-ref-7-abc"},
             "status":{"phase":"Running","containerStatuses":[{"name":"media-processor","restartCount":2,"image":"x",
              "imageID":"x","ready":false,"state":{"waiting":{"reason":"CrashLoopBackOff"}},
              "lastState":{"terminated":{"reason":"Error","exitCode":1}}}]}}]}""";
    private static final String EVENTS = """
            {"kind":"EventList","apiVersion":"v1","metadata":{},"items":[{"metadata":{"name":"e1"},
             "involvedObject":{"name":"raoa-job-ref-7-abc"},"type":"Warning","reason":"BackOff",
             "message":"Back-off restarting failed container","lastTimestamp":"2026-12-25T08:15:40Z","count":3}]}""";

    private final List<String> requests = new CopyOnWriteArrayList<>();
    private HttpServer server;
    private KubernetesClient client;

    @BeforeEach
    void start() throws Exception {
        server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        server.createContext("/", exchange -> {
            final String uri = URLDecoder.decode(exchange.getRequestURI().toString(), StandardCharsets.UTF_8);
            requests.add(uri);
            final String path = exchange.getRequestURI().getPath();
            final String body;
            final String type;
            if (path.equals("/api/v1/namespaces/raoa/pods")) {
                body = POD;
                type = "application/json";
            } else if (path.equals("/api/v1/namespaces/raoa/pods/raoa-job-ref-7-abc/log")) {
                body = uri.contains("previous=true") ? "Exception in thread main: kaputt\n"
                        : "Picked up JAVA_TOOL_OPTIONS\n";
                type = "text/plain";
            } else if (path.equals("/api/v1/namespaces/raoa/events")) {
                body = EVENTS;
                type = "application/json";
            } else {
                body = "{}";
                type = "application/json";
            }
            final byte[] bytes = body.getBytes(StandardCharsets.UTF_8);
            exchange.getResponseHeaders().add("Content-Type", type);
            exchange.sendResponseHeaders(
                    path.equals("/api/v1/namespaces/raoa/pods") || path.endsWith("/log") || path.endsWith("/events")
                            ? 200
                            : 404,
                    bytes.length);
            exchange.getResponseBody().write(bytes);
            exchange.close();
        });
        server.start();
        client = new KubernetesClientBuilder()
                .withConfig(new ConfigBuilder().withMasterUrl("http://127.0.0.1:" + server.getAddress().getPort())
                        .withNamespace("raoa").withRequestRetryBackoffLimit(0).build())
                .build();
    }

    @AfterEach
    void stop() {
        client.close();
        server.stop(0);
    }

    @Test
    void readsHowItEndedTheLogOfTheFailedRunAndTheEvents() {
        final String diagnosis = KubernetesMediaProcessor.diagnose(client, "raoa-job-ref-7");
        assertTrue(diagnosis.contains("before ended (Error, exit code 1)"), diagnosis);
        assertTrue(diagnosis.contains("(the run before the restart)"), diagnosis);
        assertTrue(diagnosis.contains("Exception in thread main: kaputt"), diagnosis);
        assertTrue(diagnosis.contains("Warning BackOff: Back-off restarting failed container (3 times)"), diagnosis);
        assertTrue(requests.stream().anyMatch(r -> r.contains("labelSelector=job-name=raoa-job-ref-7")),
                requests::toString);
        assertTrue(
                requests.stream()
                        .anyMatch(r -> r.contains("/log?") && r.contains("previous=true")
                                && r.contains("container=media-processor") && r.contains("tailLines=80")),
                requests::toString);
        assertTrue(requests.stream().anyMatch(r -> r.contains("fieldSelector=involvedObject.name=raoa-job-ref-7-abc")),
                requests::toString);
    }

    @Test
    void namesWhatCannotBeRead() {
        server.removeContext("/");
        server.createContext("/", exchange -> {
            exchange.sendResponseHeaders(403, -1);
            exchange.close();
        });
        final String diagnosis = KubernetesMediaProcessor.diagnose(client, "raoa-job-ref-7");
        assertTrue(diagnosis.startsWith("(pods not readable:"), diagnosis);
    }
}
