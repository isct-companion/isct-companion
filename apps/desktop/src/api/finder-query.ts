import { desktopBridge } from "./desktop-bridge";

export type {
  FinderAction,
  FinderPage,
  FinderRowView,
} from "@app/generated/persistence";
import type { FinderPage } from "@app/generated/persistence";
import type { FinderRequest } from "./finder-contract";
export type { FinderRequest } from "./finder-contract";

export const finderQuery = (request: FinderRequest): Promise<FinderPage> =>
  desktopBridge.finderQuery(request);
