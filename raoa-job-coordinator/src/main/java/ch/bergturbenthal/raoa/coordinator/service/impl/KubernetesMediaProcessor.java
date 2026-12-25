package ch.bergturbenthal.raoa.coordinator.service.impl;

import ch.bergturbenthal.raoa.coordinator.model.CoordinatorProperties;
import ch.bergturbenthal.raoa.coordinator.service.RemoteMediaProcessor;
import com.drew.lang.Charsets;
import io.fabric8.kubernetes.api.model.Container;
import io.fabric8.kubernetes.api.model.ContainerState;
import io.fabric8.kubernetes.api.model.ContainerStateTerminated;
import io.fabric8.kubernetes.api.model.ContainerStateWaiting;
import io.fabric8.kubernetes.api.model.ContainerStatus;
import io.fabric8.kubernetes.api.model.Event;
import io.fabric8.kubernetes.api.model.EnvVar;
import io.fabric8.kubernetes.api.model.ListOptions;
import io.fabric8.kubernetes.api.model.ObjectMeta;
import io.fabric8.kubernetes.api.model.Pod;
import io.fabric8.kubernetes.api.model.PodSpec;
import io.fabric8.kubernetes.api.model.PodStatus;
import io.fabric8.kubernetes.api.model.Quantity;
import io.fabric8.kubernetes.api.model.batch.v1.Job;
import io.fabric8.kubernetes.api.model.batch.v1.JobList;
import io.fabric8.kubernetes.api.model.batch.v1.JobStatus;
import io.fabric8.kubernetes.client.KubernetesClient;
import io.fabric8.kubernetes.client.Watch;
import io.fabric8.kubernetes.client.Watcher;
import io.fabric8.kubernetes.client.WatcherException;
import io.fabric8.kubernetes.client.dsl.MixedOperation;
import io.fabric8.kubernetes.client.dsl.ScalableResource;
import io.fabric8.kubernetes.client.utils.KubernetesSerialization;
import lombok.extern.slf4j.Slf4j;
import org.jetbrains.annotations.NotNull;
import org.springframework.stereotype.Service;
import reactor.core.publisher.Mono;
import reactor.core.publisher.MonoSink;
import reactor.core.scheduler.Scheduler;
import reactor.core.scheduler.Schedulers;

import java.io.Closeable;
import java.net.URLEncoder;
import java.time.Duration;
import java.time.Instant;
import java.util.Collection;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.UUID;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.Consumer;
import java.util.stream.Collectors;

@Slf4j
@Service
@org.springframework.context.annotation.Profile("!local")
public class KubernetesMediaProcessor implements RemoteMediaProcessor, Closeable {

    private final MixedOperation<Job, JobList, ScalableResource<Job>> jobs;
    private final String mediaProcessorTemplate;
    private final AtomicLong idCounter = new AtomicLong();
    private final Map<Long, MonoSink<Boolean>> waitingForCompletion = Collections.synchronizedMap(new HashMap<>());
    private final Scheduler scheduler;
    private final KubernetesSerialization kubernetesSerialization;
    private final Duration jobDeadline;
    private final KubernetesClient kubernetesClient;
    private Watch watch;
    /** A pod may run this long beyond the deadline before the coordinator gives up on it (the node is gone). */
    static final Duration STUCK_GRACE = Duration.ofMinutes(15);

    public KubernetesMediaProcessor(final KubernetesClient kubernetesClient, final CoordinatorProperties properties,
            ScheduledExecutorService executorService) {
        this.kubernetesClient = kubernetesClient;
        jobDeadline = properties.getJobDeadline();
        kubernetesSerialization = kubernetesClient.getKubernetesSerialization();
        jobs = kubernetesClient.batch().v1().jobs();
        mediaProcessorTemplate = properties.getMediaProcessorTemplate();
        final List<Job> initItems = jobs.list(createListOptions()).getItems();
        log.info("Found {} items in KubernetesMediaProcessor", initItems.size());
        for (final Job job : initItems) {
            final String name = job.getMetadata().getName();
            log.info("Delete old job {}", name);
            jobs.withName(name).delete();
        }
        scheduler = Schedulers.fromExecutor(executorService);

        Consumer<Job> jobStatusConsumer = resource -> {
            final ObjectMeta metadata = resource.getMetadata();
            final JobStatus status = resource.getStatus();
            final long jobId = Long.parseLong(metadata.getLabels().get("job-id"));
            final Integer failed = status.getFailed();
            if (failed != null && failed > 0) {
                log.info("Failed: " + status);
                final MonoSink<Boolean> waitingSink = waitingForCompletion.remove(jobId);
                if (waitingSink != null) {
                    // the pods go with the job: what they tell has to be read now
                    final String name = resource.getMetadata().getName();
                    log.warn("Job {} failed:\n{}", name, diagnose(kubernetesClient, name));
                    waitingSink.success(false);
                }
                jobs.withName(resource.getMetadata().getName()).delete();
            }
            final Integer succeeded = status.getSucceeded();
            if (succeeded != null && succeeded > 0) {
                jobs.withName(resource.getMetadata().getName()).delete();
                final MonoSink<Boolean> waitingSink = waitingForCompletion.remove(jobId);
                if (waitingSink != null)
                    waitingSink.success(true);
            }
        };

        executorService.scheduleWithFixedDelay(() -> {
            try {
                final List<Job> items = jobs.list(createListOptions()).getItems();
                items.forEach(jobStatusConsumer);
                items.forEach(job -> {
                    // one job that cannot be judged must not keep the others (and the restart of the watch) from it
                    try {
                        deleteIfStuck(job);
                    } catch (Exception ex) {
                        log.warn("Cannot check job {}", job.getMetadata().getName(), ex);
                    }
                });
                startWatch(jobStatusConsumer, executorService);
            } catch (Exception ex) {
                log.warn("Error polling", ex);
            }
        }, 1, 1, TimeUnit.MINUTES);

        startWatch(jobStatusConsumer, executorService);
    }

    /**
     * Kubernetes ends a pod after the deadline, but not when its node is gone: the pod stays "running" and the album
     * would wait for ever. A job whose pod started longer ago than the deadline plus a grace time is reported as failed
     * and deleted.
     */
    private void deleteIfStuck(final Job job) {
        final String name = job.getMetadata().getName();
        final List<Pod> pods = kubernetesClient.pods().withLabel("job-name", name).list().getItems();
        if (!hasStuckPod(pods, Instant.now().minus(jobDeadline).minus(STUCK_GRACE)))
            return;
        log.warn("Job {} is still running more than {} after the start of its pod, give up on it", name, jobDeadline);
        final String jobId = job.getMetadata().getLabels() == null ? null : job.getMetadata().getLabels().get("job-id");
        final MonoSink<Boolean> waitingSink = jobId == null ? null : waitingForCompletion.remove(Long.parseLong(jobId));
        if (waitingSink != null)
            waitingSink.success(false);
        jobs.withName(name).delete();
    }

    /** Lines of the log of an ended container that a failed job reports. */
    static final int LOG_LINES = 80;

    /**
     * What a failed job leaves behind, read before it is deleted (with it its pods): how each pod and container ended
     * (reason, exit code), the log of every container that ended (with {@code restartPolicy: OnFailure} the failed run
     * is the previous instance of the container, the current one has just started and has written nothing) and the
     * events of the pods (an admission error of a device, a deadline). Every part that cannot be read is named instead.
     */
    static String diagnose(final KubernetesClient kubernetesClient, final String jobName) {
        final StringBuilder out = new StringBuilder();
        final List<Pod> pods;
        try {
            pods = kubernetesClient.pods().withLabel("job-name", jobName).list().getItems();
        } catch (Exception ex) {
            return "(pods not readable: " + ex.getMessage() + ")";
        }
        out.append(describePods(pods));
        for (final Pod pod : pods) {
            final String podName = pod.getMetadata().getName();
            for (final ContainerStatus container : containerStatuses(pod)) {
                if (container.getLastState() != null && container.getLastState().getTerminated() != null)
                    appendLog(kubernetesClient, out, podName, container.getName(), true);
                if (container.getState() != null && container.getState().getTerminated() != null)
                    appendLog(kubernetesClient, out, podName, container.getName(), false);
            }
            try {
                final List<Event> events = kubernetesClient.v1().events().withField("involvedObject.name", podName)
                        .list().getItems();
                for (final Event event : events)
                    out.append("\nevent ").append(podName).append(": ").append(describeEvent(event));
            } catch (Exception ex) {
                out.append("\n(events of ").append(podName).append(" not readable: ").append(ex.getMessage())
                        .append(')');
            }
        }
        return out.toString();
    }

    private static void appendLog(final KubernetesClient kubernetesClient, final StringBuilder out, final String pod,
            final String container, final boolean previous) {
        out.append("\n--- log of ").append(pod).append('/').append(container)
                .append(previous ? " (the run before the restart)" : " (the last run)").append(", last ")
                .append(LOG_LINES).append(" lines ---\n");
        try {
            final var resource = kubernetesClient.pods().withName(pod).inContainer(container);
            out.append(previous ? resource.terminated().tailingLines(LOG_LINES).getLog()
                    : resource.tailingLines(LOG_LINES).getLog());
        } catch (Exception ex) {
            out.append("(not readable: ").append(ex.getMessage()).append(')');
        }
    }

    private static List<ContainerStatus> containerStatuses(final Pod pod) {
        final PodStatus status = pod.getStatus();
        if (status == null)
            return List.of();
        return java.util.stream.Stream
                .concat(Objects.requireNonNullElse(status.getInitContainerStatuses(), List.<ContainerStatus> of())
                        .stream(),
                        Objects.requireNonNullElse(status.getContainerStatuses(), List.<ContainerStatus> of()).stream())
                .toList();
    }

    /**
     * One line per pod (phase, reason) and per container (restarts, how it is now and how its run before ended), e.g.
     * {@code container media-processor: restarts 2, now waiting (CrashLoopBackOff), before ended (Error, exit code 1)}.
     */
    static String describePods(final Collection<Pod> pods) {
        if (pods.isEmpty())
            return "no pod found (deleted already, or never started)";
        final StringBuilder out = new StringBuilder();
        for (final Pod pod : pods) {
            final PodStatus status = pod.getStatus();
            if (!out.isEmpty())
                out.append('\n');
            out.append("pod ").append(pod.getMetadata() == null ? "?" : pod.getMetadata().getName());
            if (status == null) {
                out.append(": no status");
                continue;
            }
            out.append(": ").append(status.getPhase());
            if (status.getReason() != null)
                out.append(" (").append(status.getReason()).append(')');
            if (status.getMessage() != null)
                out.append(": ").append(status.getMessage());
            for (final ContainerStatus container : containerStatuses(pod)) {
                out.append("\n  container ").append(container.getName()).append(": restarts ")
                        .append(container.getRestartCount()).append(", now ").append(describe(container.getState()));
                if (container.getLastState() != null && container.getLastState().getTerminated() != null)
                    out.append(", before ").append(describe(container.getLastState()));
            }
        }
        return out.toString();
    }

    static String describe(final ContainerState state) {
        if (state == null)
            return "unknown";
        final ContainerStateTerminated terminated = state.getTerminated();
        if (terminated != null) {
            final StringBuilder out = new StringBuilder("ended (").append(terminated.getReason()).append(", exit code ")
                    .append(terminated.getExitCode());
            if (terminated.getSignal() != null)
                out.append(", signal ").append(terminated.getSignal());
            if (terminated.getStartedAt() != null)
                out.append(", ").append(terminated.getStartedAt()).append(" to ").append(terminated.getFinishedAt());
            if (terminated.getMessage() != null)
                out.append(": ").append(terminated.getMessage().strip());
            return out.append(')').toString();
        }
        final ContainerStateWaiting waiting = state.getWaiting();
        if (waiting != null)
            return "waiting (" + waiting.getReason() + (waiting.getMessage() == null ? "" : ": " + waiting.getMessage())
                    + ")";
        if (state.getRunning() != null)
            return "running since " + state.getRunning().getStartedAt();
        return "unknown";
    }

    static String describeEvent(final Event event) {
        final String time = event.getLastTimestamp() != null ? event.getLastTimestamp()
                : event.getEventTime() != null ? event.getEventTime().getTime() : "?";
        return time + " " + event.getType() + " " + event.getReason() + ": " + event.getMessage()
                + (event.getCount() != null && event.getCount() > 1 ? " (" + event.getCount() + " times)" : "");
    }

    /** Whether a pod that is neither finished nor failed was started before {@code startedBefore}. */
    static boolean hasStuckPod(final Collection<Pod> pods, final Instant startedBefore) {
        return pods.stream().map(Pod::getStatus)
                .filter(status -> status != null && status.getStartTime() != null
                        && !"Succeeded".equals(status.getPhase()) && !"Failed".equals(status.getPhase()))
                .anyMatch(status -> Instant.parse(status.getStartTime()).isBefore(startedBefore));
    }

    @NotNull
    private ListOptions createListOptions() {
        final String label = "coordinator";
        final String value = "raoa-job-coordinator";
        return createListOptions(label, value);
    }

    @NotNull
    private ListOptions createListOptions(final String label, final String value) {
        final ListOptions listOptions = new ListOptions();
        listOptions.setLabelSelector(label + "=" + value);
        return listOptions;
    }

    private synchronized void startWatch(final Consumer<Job> jobStatusConsumer,
            final ScheduledExecutorService executorService) {
        // log.info("Start Watch");
        if (watch != null)
            watch.close();
        watch = jobs.watch(createListOptions(), new Watcher<>() {
            @Override
            public void eventReceived(final Action action, final Job resource) {
                try {
                    jobStatusConsumer.accept(resource);
                } catch (Exception ex) {
                    log.warn("Error processing watch update", ex);
                }
            }

            @Override
            public void onClose(final WatcherException cause) {
                if (cause != null)
                    log.warn("Closed watch", cause);
            }
        });
    }

    @Override
    public Mono<Boolean> processFiles(final UUID album, final Collection<String> files,
            Map<String, Quantity> additionalResources) {

        // log.info("Created " + createdJob);
        return Mono.<Boolean> create(sink -> {
            final String fileList = files.stream().map(s -> URLEncoder.encode(s, Charsets.UTF_8))
                    .collect(Collectors.joining(","));
            final long jobId = idCounter.incrementAndGet();
            final Job jobData = kubernetesSerialization.unmarshal(mediaProcessorTemplate, Job.class);
            // log.info("Created " + createdJob);
            final ObjectMeta metadata = jobData.getMetadata();
            metadata.setLabels(Map.of("coordinator", "raoa-job-coordinator", "job-id", String.valueOf(jobId)));
            metadata.setName("raoa-job-ref-" + jobId);
            final PodSpec podSpec = jobData.getSpec().getTemplate().getSpec();
            podSpec.getSecurityContext().getSupplementalGroups().add(44l);
            podSpec.setActiveDeadlineSeconds(jobDeadline.toSeconds());
            jobData.getSpec().setBackoffLimit(2);
            final Container processorContainer = podSpec.getContainers().stream()
                    .filter(container -> container.getName().equals("media-processor")).findFirst()
                    .orElseThrow(() -> new RuntimeException("No container named media-processor"));
            final Map<String, Quantity> limits = processorContainer.getResources().getLimits();
            limits.putAll(additionalResources);
            final List<EnvVar> env = processorContainer.getEnv();
            env.removeIf(envVar -> {
                final String name = envVar.getName();
                return name.equals("RAOA_JOB_REPOSITORY") || name.equals("RAOA_JOB_FILES");
            });
            env.add(new EnvVar("RAOA_JOB_REPOSITORY", album.toString(), null));
            env.add(new EnvVar("RAOA_JOB_FILES", fileList, null));

            final ScalableResource<Job> expandedJob = jobs.resource(jobData);

            AtomicBoolean started = new AtomicBoolean(false);
            waitingForCompletion.put(jobId, sink);
            sink.onRequest(count -> {
                if (count > 0) {
                    if (started.compareAndSet(false, true)) {
                        log.info("Started waiting for job {}", jobId);
                        expandedJob.create();
                    }
                }
            });

            sink.onCancel(() -> {
                final MonoSink<Boolean> removed = waitingForCompletion.remove(jobId);
                expandedJob.delete();
                if (removed != null)
                    removed.success(false);
            });
            sink.onDispose(() -> {
                final MonoSink<Boolean> remove = waitingForCompletion.remove(jobId);
                if (remove != null) {
                    log.warn("Dispose without close " + jobId);
                    remove.success(false);
                }
            });
        }).publishOn(scheduler);
    }

    @Override
    public void close() {
        if (watch != null)
            watch.close();
    }
}
