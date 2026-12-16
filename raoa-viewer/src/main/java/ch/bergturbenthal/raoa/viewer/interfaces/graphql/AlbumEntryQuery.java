package ch.bergturbenthal.raoa.viewer.interfaces.graphql;

import ch.bergturbenthal.raoa.elastic.model.AlbumEntryData;
import ch.bergturbenthal.raoa.viewer.model.graphql.AlbumEntry;
import java.time.OffsetDateTime;
import org.eclipse.jgit.lib.ObjectId;
import java.time.ZoneOffset;
import java.util.Collections;
import java.util.Optional;
import java.util.Set;
import java.util.function.Function;
import ch.bergturbenthal.raoa.libs.service.ThumbnailFilenameService;
import ch.bergturbenthal.raoa.viewer.interfaces.AlbumListController;
import ch.bergturbenthal.raoa.viewer.service.impl.MediaUrlSigner;
import org.springframework.graphql.data.method.annotation.Argument;
import org.springframework.graphql.data.method.annotation.SchemaMapping;
import org.springframework.stereotype.Controller;

@Controller
public class AlbumEntryQuery {
    private static final String TYPE_NAME = "AlbumEntry";

    private final MediaUrlSigner mediaUrlSigner;
    private final ThumbnailFilenameService thumbnailFilenameService;

    public AlbumEntryQuery(final MediaUrlSigner mediaUrlSigner,
            final ThumbnailFilenameService thumbnailFilenameService) {
        this.mediaUrlSigner = mediaUrlSigner;
        this.thumbnailFilenameService = thumbnailFilenameService;
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public String contentType(AlbumEntry entry) {
        return extractDataEntryValue(entry, AlbumEntryData::getContentType);
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public String entryUri(AlbumEntry entry) {
        return entry.getAlbum().getContext().getContexRootPath() + "/rest/album/" + entry.getAlbum().getId().toString()
                + "/" + entry.getId();
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public String thumbnailUri(AlbumEntry entry) {
        return entryUri(entry) + "/thumbnail";
    }

    /**
     * Link to a video preview which a video tag can load directly (with range requests). The link is signed, access to
     * the album was already checked when this entry was reached.
     */
    @SchemaMapping(typeName = TYPE_NAME)
    public String videoStreamUri(AlbumEntry entry, @Argument int maxLength) {
        // not converted yet: no link (the client says so instead of showing a player that stays black)
        if (!thumbnailFilenameService
                .findVideoThumbnailOf(entry.getAlbum().getId(), ObjectId.fromString(entry.getId()), maxLength).exists())
            return null;
        final MediaUrlSigner.Signature signature = mediaUrlSigner.sign(entry.getAlbum().getId(), entry.getId(),
                AlbumListController.VIDEO_LINK_KIND, maxLength);
        return entryUri(entry) + "/videothumbnail?maxLength=" + maxLength + "&exp=" + signature.expiry() + "&sig="
                + signature.signature();
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public String originalUri(AlbumEntry entry) {
        return entryUri(entry) + "/original";
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public OffsetDateTime created(AlbumEntry entry) {
        return Optional.ofNullable(extractDataEntryValue(entry, AlbumEntryData::getCreateTime))
                .map(i -> i.atOffset(ZoneOffset.UTC)).orElse(null);
    }

    public <T> T extractDataEntryValue(final AlbumEntry entry, final Function<AlbumEntryData, T> function) {
        return function.apply(entry.getElDataEntry());
    }

    public <T> T extractDataEntryValue(final AlbumEntry entry, final Function<AlbumEntryData, T> function,
            T defaultValue) {
        final T result = function.apply(entry.getElDataEntry());
        if (result == null)
            return defaultValue;
        return result;
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public Integer width(AlbumEntry entry) {
        return extractDataEntryValue(entry, AlbumEntryData::getWidth);
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public Integer height(AlbumEntry entry) {
        return extractDataEntryValue(entry, AlbumEntryData::getHeight);
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public String cameraModel(AlbumEntry entry) {
        return extractDataEntryValue(entry, AlbumEntryData::getCameraModel);
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public String cameraManufacturer(AlbumEntry entry) {
        return extractDataEntryValue(entry, AlbumEntryData::getCameraManufacturer);
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public Double focalLength(AlbumEntry entry) {
        return extractDataEntryValue(entry, AlbumEntryData::getFocalLength);
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public Double fNumber(AlbumEntry entry) {
        return extractDataEntryValue(entry, AlbumEntryData::getFNumber);
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public Integer targetWidth(AlbumEntry entry) {
        return extractDataEntryValue(entry, AlbumEntryData::getTargetWidth);
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public Integer targetHeight(AlbumEntry entry) {
        return extractDataEntryValue(entry, AlbumEntryData::getTargetHeight);
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public Double focalLength35(AlbumEntry entry) {
        return extractDataEntryValue(entry, AlbumEntryData::getFocalLength35);
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public Double exposureTime(AlbumEntry entry) {
        return extractDataEntryValue(entry, AlbumEntryData::getExposureTime);
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public Integer isoSpeedRatings(AlbumEntry entry) {
        return extractDataEntryValue(entry, AlbumEntryData::getIsoSpeedRatings);
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public Set<String> keywords(AlbumEntry entry) {
        return extractDataEntryValue(entry, AlbumEntryData::getKeywords, Collections.emptySet());
    }

    @SchemaMapping(typeName = TYPE_NAME)
    public String name(AlbumEntry entry) {
        return entry.getElDataEntry().getFilename();
    }
}
