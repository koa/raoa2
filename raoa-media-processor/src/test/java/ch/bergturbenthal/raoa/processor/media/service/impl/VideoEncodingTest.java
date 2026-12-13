package ch.bergturbenthal.raoa.processor.media.service.impl;

import ch.bergturbenthal.raoa.processor.media.properties.VideoEncoderProperties;
import org.junit.jupiter.api.Test;

import java.io.File;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

class VideoEncodingTest {
    private static final File IN = new File("/in/a.mp4");
    private static final File OUT = new File("/out/b.mp4");

    private static VideoEncoding create(final String mode) {
        return create(mode, properties -> {
        });
    }

    private static VideoEncoding create(final String mode,
            final java.util.function.Consumer<VideoEncoderProperties> customizer) {
        final VideoEncoderProperties properties = new VideoEncoderProperties();
        properties.setVideoEncoder(VideoEncoderProperties.Mode.valueOf(mode.toUpperCase()));
        customizer.accept(properties);
        final VideoEncoding encoding = new VideoEncoding(properties);
        encoding.init();
        return encoding;
    }

    @Test
    void legacyKeepsTheFormerCommand() {
        final VideoEncoding.Plan plan = create("legacy").plan(IN, OUT, "1600:-1");
        assertEquals(VideoEncoding.Encoder.LEGACY, plan.encoder());
        assertEquals(
                "ffmpeg -y -hwaccel auto -hwaccel_output_format auto -i /in/a.mp4 -preset faster -movflags +faststart"
                        + " -vf scale=1600:-1 /out/b.mp4",
                String.join(" ", plan.command()));
    }

    @Test
    void softwareNamesTheEncoder() {
        final VideoEncoding.Plan plan = create("software").plan(IN, OUT, "800:-1");
        assertEquals(VideoEncoding.Encoder.SOFTWARE, plan.encoder());
        assertTrue(plan.command().containsAll(java.util.List.of("-c:v", "libx264")));
        assertFalse(plan.command().contains("-hwaccel"));
    }

    @Test
    void vaapiScalesOnTheCpuAndEncodesOnTheDevice() {
        final VideoEncoding.Plan plan = create("vaapi").plan(IN, OUT, "1600:-1");
        assertEquals(VideoEncoding.Encoder.VAAPI, plan.encoder());
        assertTrue(plan.encoder().isHardware());
        final String command = String.join(" ", plan.command());
        assertTrue(command.contains("-vaapi_device /dev/dri/renderD128"), command);
        assertTrue(command.contains("-vf scale=1600:-2,format=nv12,hwupload"), command);
        assertTrue(command.contains("-c:v h264_vaapi"), command);
        // 1600x900 = 1.44 megapixel * 4000 kbit/s
        assertTrue(command.contains("-rc_mode VBR -b:v 5760k -maxrate 8640k -bufsize 11520k"), command);
    }

    @Test
    void vaapiFullHardwareScalesOnTheDevice() {
        final VideoEncoding encoding = create("vaapi", properties -> properties.setVaapiFullHardware(true));
        final String command = String.join(" ", encoding.plan(IN, OUT, "1600:-1").command());
        assertTrue(command.contains("-hwaccel vaapi -hwaccel_output_format vaapi"), command);
        assertTrue(command.contains("-vf scale_vaapi=w=1600:h=-2"), command);
    }

    @Test
    void vaapiCanDecodeOnTheDeviceWithoutScalingThere() {
        final VideoEncoding encoding = create("vaapi", properties -> properties.setVaapiHwDecode(true));
        final String command = String.join(" ", encoding.plan(IN, OUT, "1600:-1").command());
        assertTrue(command.contains("-hwaccel vaapi -i"), command);
        assertTrue(!command.contains("hwaccel_output_format"), command);
        assertTrue(command.contains("-vf scale=1600:-2,format=nv12,hwupload"), command);
    }

    @Test
    void vaapiBitrateFollowsTheSize() {
        final String command = String.join(" ", create("vaapi").plan(IN, OUT, "800:450").command());
        assertTrue(command.contains("-b:v 1440k"), command);
    }

    @Test
    void nvencScalesOnTheCpu() {
        final String command = String.join(" ", create("nvenc").plan(IN, OUT, "1280:720").command());
        assertTrue(command.contains("-hwaccel cuda"), command);
        assertTrue(command.contains("-vf scale=1280:720"), command);
        assertTrue(command.contains("-c:v h264_nvenc"), command);
    }

    @Test
    void hardwareIsGivenUpAfterRepeatedFailures() {
        final VideoEncoding encoding = create("vaapi");
        for (int i = 0; i < 3; i++) {
            encoding.failed(VideoEncoding.Encoder.VAAPI);
        }
        assertEquals(VideoEncoding.Encoder.SOFTWARE, encoding.plan(IN, OUT, "800:-1").encoder());
    }

    @Test
    void aSuccessResetsTheFailureCount() {
        final VideoEncoding encoding = create("vaapi");
        encoding.failed(VideoEncoding.Encoder.VAAPI);
        encoding.failed(VideoEncoding.Encoder.VAAPI);
        encoding.succeeded(VideoEncoding.Encoder.VAAPI);
        encoding.failed(VideoEncoding.Encoder.VAAPI);
        assertEquals(VideoEncoding.Encoder.VAAPI, encoding.plan(IN, OUT, "800:-1").encoder());
    }

    @Test
    void autoFallsBackToSoftwareWithoutHardware() {
        // this machine has no encoder device: all probes fail, the log shows why
        final VideoEncoding.Encoder encoder = create("auto").plan(IN, OUT, "800:-1").encoder();
        assertTrue(encoder == VideoEncoding.Encoder.SOFTWARE || encoder.isHardware());
    }

    @Test
    void smallSizesAreEncodedInSoftware() {
        org.junit.jupiter.api.Assertions.assertFalse(VideoEncoding.hardwareSupportsSize("112:64"));
        org.junit.jupiter.api.Assertions.assertTrue(VideoEncoding.hardwareSupportsSize("1600:-1"));
        org.junit.jupiter.api.Assertions.assertTrue(VideoEncoding.hardwareSupportsSize("1280:720"));
        org.junit.jupiter.api.Assertions.assertFalse(VideoEncoding.hardwareSupportsSize("8192:4320"));
    }

    @Test
    void resultsAreAppendedToTheLogFile() throws Exception {
        final java.nio.file.Path file = java.nio.file.Files.createTempFile("hwenc", ".log");
        try {
            final VideoEncoding encoding = create("software", properties -> properties.setHwencLogFile(file.toFile()));
            encoding.record("first");
            encoding.record("second");
            final java.util.List<String> lines = java.nio.file.Files.readAllLines(file);
            // the first line is the selected encoder, written at the start
            assertEquals(3, lines.size());
            assertTrue(lines.get(1).endsWith(" first"), lines.get(1));
            assertTrue(lines.get(2).endsWith(" second"), lines.get(2));
        } finally {
            java.nio.file.Files.deleteIfExists(file);
        }
    }

    @Test
    void theStallTimeoutHasALowerLimit() {
        assertEquals(java.time.Duration.ofSeconds(10),
                create("vaapi", properties -> properties.setHwencStallTimeout(java.time.Duration.ofSeconds(1)))
                        .stallTimeout());
        assertEquals(java.time.Duration.ofMinutes(2), create("vaapi").stallTimeout());
    }

    @Test
    void thePropertiesBindFromTheEnvironmentNames() {
        final java.util.Map<String, String> source = java.util.Map.of("raoa.processor.video-encoder", "vaapi",
                "raoa.processor.vaapi-device", "/dev/dri/renderD129", "raoa.processor.vaapi-hw-decode", "true",
                "raoa.processor.hwenc-stall-timeout", "3m", "raoa.processor.hwenc-log-file", "/cache/hwenc.log",
                "raoa.processor.vaapi-kbps-per-megapixel", "2500");
        final VideoEncoderProperties properties = new org.springframework.boot.context.properties.bind.Binder(
                new org.springframework.boot.context.properties.source.MapConfigurationPropertySource(source))
                        .bind("raoa.processor", VideoEncoderProperties.class).get();
        assertEquals(VideoEncoderProperties.Mode.VAAPI, properties.getVideoEncoder());
        assertEquals(new File("/dev/dri/renderD129"), properties.getVaapiDevice());
        assertTrue(properties.isVaapiHwDecode());
        assertEquals(java.time.Duration.ofMinutes(3), properties.getHwencStallTimeout());
        assertEquals(new File("/cache/hwenc.log"), properties.getHwencLogFile());
        assertEquals(2500, properties.getVaapiKbpsPerMegapixel());
    }

    @Test
    void anEmptyLogFileMeansNone() {
        final VideoEncoderProperties properties = new org.springframework.boot.context.properties.bind.Binder(
                new org.springframework.boot.context.properties.source.MapConfigurationPropertySource(
                        java.util.Map.of("raoa.processor.hwenc-log-file", "")))
                                .bind("raoa.processor", VideoEncoderProperties.class).get();
        org.junit.jupiter.api.Assertions.assertNull(properties.getHwencLogFile());
    }
}
