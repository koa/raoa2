package ch.bergturbenthal.raoa.coordinator.service.impl;

import io.fabric8.kubernetes.api.model.ContainerStatusBuilder;
import io.fabric8.kubernetes.api.model.EventBuilder;
import io.fabric8.kubernetes.api.model.Pod;
import io.fabric8.kubernetes.api.model.PodBuilder;
import org.junit.jupiter.api.Test;

import java.time.Instant;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

class KubernetesMediaProcessorTest {
    private static final Instant LIMIT = Instant.parse("2026-12-18T12:00:00Z");

    private static Pod pod(final String phase, final String startTime) {
        return new PodBuilder().withNewStatus().withPhase(phase).withStartTime(startTime).endStatus().build();
    }

    @Test
    void runningPodStartedBeforeTheLimitIsStuck() {
        assertTrue(KubernetesMediaProcessor.hasStuckPod(List.of(pod("Running", "2026-12-18T11:59:00Z")), LIMIT));
    }

    @Test
    void runningPodStartedAfterTheLimitIsNot() {
        assertFalse(KubernetesMediaProcessor.hasStuckPod(List.of(pod("Running", "2026-12-18T12:01:00Z")), LIMIT));
    }

    @Test
    void pendingPodWithoutStartDoesNotCount() {
        assertFalse(KubernetesMediaProcessor.hasStuckPod(List.of(pod("Pending", null)), LIMIT));
    }

    @Test
    void finishedPodsDoNotCount() {
        assertFalse(KubernetesMediaProcessor.hasStuckPod(
                List.of(pod("Succeeded", "2026-12-18T01:00:00Z"), pod("Failed", "2026-12-18T01:00:00Z")), LIMIT));
    }

    @Test
    void oneStuckPodAmongOthersIsEnough() {
        assertTrue(KubernetesMediaProcessor.hasStuckPod(
                List.of(pod("Failed", "2026-12-18T01:00:00Z"), pod("Running", "2026-12-18T02:00:00Z")), LIMIT));
    }

    /** The run that failed is the previous instance of the container: its reason and exit code are what counts. */
    @Test
    void describesHowTheContainerEnded() {
        final Pod pod = new PodBuilder().withNewMetadata().withName("raoa-job-ref-7-abc").endMetadata().withNewStatus()
                .withPhase("Running")
                .withContainerStatuses(new ContainerStatusBuilder().withName("media-processor").withRestartCount(2)
                        .withNewState().withNewWaiting().withReason("CrashLoopBackOff").endWaiting().endState()
                        .withNewLastState().withNewTerminated().withReason("Error").withExitCode(1)
                        .withStartedAt("2026-12-25T08:16:30Z").withFinishedAt("2026-12-25T08:16:41Z").endTerminated()
                        .endLastState().build())
                .endStatus().build();
        assertEquals("""
                pod raoa-job-ref-7-abc: Running
                  container media-processor: restarts 2, now waiting (CrashLoopBackOff), before ended (Error, exit \
                code 1, 2026-12-25T08:16:30Z to 2026-12-25T08:16:41Z)""",
                KubernetesMediaProcessor.describePods(List.of(pod)));
    }

    @Test
    void describesAFailedPodWithoutContainers() {
        final Pod pod = new PodBuilder().withNewMetadata().withName("p").endMetadata().withNewStatus()
                .withPhase("Failed").withReason("UnexpectedAdmissionError")
                .withMessage("Allocate failed due to no healthy devices present").endStatus().build();
        assertEquals("pod p: Failed (UnexpectedAdmissionError): Allocate failed due to no healthy devices present",
                KubernetesMediaProcessor.describePods(List.of(pod)));
        assertEquals("no pod found (deleted already, or never started)",
                KubernetesMediaProcessor.describePods(List.of()));
    }

    @Test
    void describesAnOomKill() {
        final Pod pod = new PodBuilder().withNewMetadata().withName("p").endMetadata().withNewStatus()
                .withPhase("Failed")
                .withContainerStatuses(new ContainerStatusBuilder().withName("media-processor").withRestartCount(0)
                        .withNewState().withNewTerminated().withReason("OOMKilled").withExitCode(137).endTerminated()
                        .endState().build())
                .endStatus().build();
        assertEquals("pod p: Failed\n  container media-processor: restarts 0, now ended (OOMKilled, exit code 137)",
                KubernetesMediaProcessor.describePods(List.of(pod)));
    }

    @Test
    void describesAnEvent() {
        assertEquals("2026-12-25T08:15:40Z Warning BackOff: Back-off restarting failed container (3 times)",
                KubernetesMediaProcessor.describeEvent(new EventBuilder().withLastTimestamp("2026-12-25T08:15:40Z")
                        .withType("Warning").withReason("BackOff").withMessage("Back-off restarting failed container")
                        .withCount(3).build()));
    }
}
