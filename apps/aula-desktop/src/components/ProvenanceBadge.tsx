import type { DataProvenance, StateOrigin } from "../types/aula";

export function ProvenanceBadge({ provenance }: { provenance: DataProvenance }) {
  switch (provenance) {
    case "measured":
      return <span className="badge badge-ok">Measured</span>;
    case "cached":
      return <span className="badge badge-info">Cached</span>;
    case "estimated":
      return <span className="badge badge-warn">Estimated</span>;
    case "unverified":
      return <span className="badge badge-warn">Unverified</span>;
    case "unavailable":
      return <span className="badge badge-muted">Unavailable</span>;
  }
}

export function StateOriginBadge({ origin }: { origin: StateOrigin }) {
  switch (origin) {
    case "verified_hardware":
      return <span className="badge badge-ok">Verified Hardware</span>;
    case "cached_local":
      return <span className="badge badge-info">Cached Local Draft</span>;
    case "default_template":
      return <span className="badge badge-muted">Default Template</span>;
  }
}
