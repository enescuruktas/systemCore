import type { CapabilityState } from "../types/aula";

interface Props {
  state: CapabilityState;
}

export function CapabilityBadge({ state }: Props) {
  switch (state.status) {
    case "supported":
      return (
        <span className="badge badge-ok" title={state.detail ?? "Supported"}>
          Supported
        </span>
      );
    case "unsupported":
      return (
        <span className="badge badge-muted" title={state.reason}>
          Unsupported
        </span>
      );
    case "access_denied":
      return (
        <span className="badge badge-danger" title={state.reason}>
          Access Denied
        </span>
      );
    case "unknown":
      return (
        <span className="badge badge-warn" title={state.reason}>
          Unverified
        </span>
      );
  }
}
