import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./ipc";

export const queryKeys = {
  settings: ["settings"] as const,
  appInfo: ["app-info"] as const,
  taskRuns: ["task-runs"] as const,
  dashboard: (workspace?: string | null) => ["dashboard", workspace ?? null] as const,
  agents: (workspace?: string | null) => ["agents", workspace ?? null] as const,
  configLocations: (workspace?: string | null) => ["config-locations", workspace ?? null] as const,
  skills: (workspace?: string | null) => ["skills", workspace ?? null] as const,
  mcp: (workspace?: string | null) => ["mcp", workspace ?? null] as const,
  securityFindings: ["security-findings"] as const,
  securitySummary: ["security-summary"] as const,
  diagnostics: ["diagnostics"] as const,
  backups: ["backups"] as const,
  operations: (limit: number) => ["operations", limit] as const,
};

export function useAppSettings() {
  return useQuery({
    queryKey: queryKeys.settings,
    queryFn: api.settings.get,
    staleTime: 30_000,
  });
}

export function useCurrentWorkspace(): string | null {
  const settings = useAppSettings();
  return settings.data?.workspace ?? null;
}

export function useInvalidateAll() {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries();
}

// Only the shell owns the timer. A selected run refreshes when its revision
// changes. The other pages receive counts without retaining task output.
export function useTaskRuns(poll = false) {
  return useQuery({
    queryKey: queryKeys.taskRuns,
    queryFn: api.tasks.runs,
    staleTime: 1_000,
    refetchInterval: (query) =>
      poll && query.state.data?.some((run) => run.status === "running") ? 1_000 : false,
  });
}
