export interface Track {
  id: number;
  filepath: string;
  filename: string | null;
  title: string | null;
  artist: string | null;
  duration: number | null;
  addedAt: string | null;
}

export interface SpectrumTag {
  name: string;
  score: number;
}

export interface TrackFilters {
  search?: string;
  binaryTags?: string[];
  spectrumFilters?: SpectrumFilter[];
}

export interface SpectrumFilter {
  name: string;
  min?: number;
  max?: number;
}

export interface ScanResult {
  added: number;
  skipped: number;
  errors: Array<{ file: string; error: string }>;
}

export interface Stats {
  total: number;
  binaryTags: number;
  spectrumTags: number;
}

export interface UpdateTrackData {
  id: number;
  title: string | null;
  artist: string | null;
}
