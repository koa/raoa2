package ch.bergturbenthal.raoa.coordinator.service.impl;

import ch.bergturbenthal.raoa.coordinator.model.CoordinatorProperties;
import ch.bergturbenthal.raoa.coordinator.service.RemoteMediaProcessor;
import com.drew.lang.Charsets;
import io.fabric8.kubernetes.api.model.Container;
import io.fabric8.kubernetes.api.model.EnvVar;
import io.fabric8.kubernetes.api.model.ListOptions;
import io.fabric8.kubernetes.api.model.ObjectMeta;
import io.fabric8.kubernetes.api.model.Pod;
import io.fabric8.kubernetes.api.model.PodSpec;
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
                    log.warn("Job Failed: " + jobs.withName(resource.getMetadata().getName()).getLog(true));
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
