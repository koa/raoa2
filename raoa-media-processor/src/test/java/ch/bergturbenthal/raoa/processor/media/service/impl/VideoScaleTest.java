package ch.bergturbenthal.raoa.processor.media.service.impl;

import static org.junit.jupiter.api.Assertions.assertEquals;

import java.util.Optional;
import org.junit.jupiter.api.Test;

class VideoScaleTest {
    @Test
    void aVideoIsNeverScaledUpBeyondItsSource() {
        assertEquals("1920:1080", DefaultProcessor.videoScale(3200, Optional.of(1920), Optional.of(1080)));
        assertEquals("1600:900", DefaultProcessor.videoScale(1600, Optional.of(1920), Optional.of(1080)));
        assertEquals("1080:1920", DefaultProcessor.videoScale(3200, Optional.of(1080), Optional.of(1920)));
    }

    @Test
    void theStillImageIsTakenAtAThirdInSecondsThatFfmpegReads() {
        final java.util.Locale before = java.util.Locale.getDefault();
        try {
            for (final java.util.Locale locale : new java.util.Locale[] { java.util.Locale.GERMANY, java.util.Locale.US,
                    java.util.Locale.of("de", "CH") }) {
                java.util.Locale.setDefault(locale);
                assertEquals("1821.000", DefaultProcessor.thumbnailPosition(java.time.Duration.ofSeconds(5463)),
                        locale.toString());
                assertEquals("0.500", DefaultProcessor.thumbnailPosition(java.time.Duration.ofMillis(1500)));
            }
        } finally {
            java.util.Locale.setDefault(before);
        }
    }

    @Test
    void withoutASizeTheTargetWidthIsUsed() {
        assertEquals("800:-1", DefaultProcessor.videoScale(800, Optional.empty(), Optional.empty()));
    }

    @Test
    void probesTheSizeOfAVideoWhenFfprobeIsInstalled() throws Exception {
        final var dir = java.nio.file.Files.createTempDirectory("probe");
        final var file = dir.resolve("t.mp4").toFile();
        boolean made;
        try {
            final Process p = new ProcessBuilder("ffmpeg", "-y", "-f", "lavfi", "-i", "color=c=red:s=320x180:d=1",
                    file.getAbsolutePath()).redirectErrorStream(true).start();
            p.getInputStream().readAllBytes();
            made = p.waitFor() == 0;
        } catch (java.io.IOException ex) {
            made = false;
        }
        org.junit.jupiter.api.Assumptions.assumeTrue(made, "no ffmpeg");
        final var size = VideoProbe.size(file).orElseThrow();
        assertEquals(320, size[0]);
        assertEquals(180, size[1]);
        file.delete();
        dir.toFile().delete();
    }
}
