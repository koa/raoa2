package ch.bergturbenthal.raoa.coordinator.service.impl;

import io.fabric8.kubernetes.api.model.Pod;
import io.fabric8.kubernetes.api.model.PodBuilder;
import org.junit.jupiter.api.Test;

import java.time.Instant;
import java.util.List;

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
}
