import type { DataProvenance, StateOrigin } from "../types/aula";

export function ProvenanceBadge({ provenance }: { provenance: DataProvenance }) {
  switch (provenance) {
    case "measured":
      return <span className="badge badge-ok">Ölçüldü</span>;
    case "cached":
      return <span className="badge badge-info">Önbellekte</span>;
    case "estimated":
      return <span className="badge badge-warn">Tahmini</span>;
    case "unverified":
      return <span className="badge badge-warn">Doğrulanmadı</span>;
    case "unavailable":
      return <span className="badge badge-muted">Kullanılamıyor</span>;
  }
}

export function StateOriginBadge({ origin }: { origin: StateOrigin }) {
  switch (origin) {
    case "verified_hardware":
      return <span className="badge badge-ok">Doğrulanmış Donanım</span>;
    case "cached_local":
      return <span className="badge badge-info">Yerel Önbellek Taslağı</span>;
    case "default_template":
      return <span className="badge badge-muted">Varsayılan Şablon</span>;
  }
}
