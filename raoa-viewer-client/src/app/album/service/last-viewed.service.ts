import {Injectable} from '@angular/core';

/**
 * The photo that the single view showed last: the album page scrolls to it when it is shown again, otherwise it
 * stays where it was opened, however far the user went on in the single view.
 */
@Injectable({providedIn: 'root'})
export class LastViewedService {
    private last: { albumId: string, timestamp: number } | undefined;

    public set(albumId: string, timestamp: number) {
        this.last = {albumId, timestamp};
    }

    /** Returns the time of the last viewed photo of this album once, then forgets it. */
    public take(albumId: string): number | undefined {
        const found = this.last;
        this.last = undefined;
        return found && found.albumId === albumId ? found.timestamp : undefined;
    }
}
