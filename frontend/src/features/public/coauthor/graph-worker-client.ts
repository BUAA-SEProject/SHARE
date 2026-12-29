import Graph from 'graphology'
import type { SerializedGraph } from 'graphology-types'
import {
  buildTeamSuperGraph,
  type CoauthorEdgeAttrs,
  type CoauthorGraph,
  type CoauthorNodeAttrs,
  type CommunitySummary,
  type EgoGraphResult,
  type EgoGraphStats,
  type EgoPipelineInput,
  type TeamDetailGraphResult,
  type TeamDetailGraphStats,
  type TeamDetailPipelineInput,
  type TeamLegendItem,
  type TeamSuperGraphPipelineInput,
  type TeamSuperGraphResult,
  type TeamSuperGraphStats,
} from './graph-core.ts'

const SUPERGRAPH_WORKER_THRESHOLD = 200

type WorkerResponse =
  | {
      id: number
      ok: true
      kind: 'ego'
      graphData: SerializedGraph<CoauthorNodeAttrs, CoauthorEdgeAttrs>
      communities: CommunitySummary[]
      stats: EgoGraphStats
    }
  | {
      id: number
      ok: true
      kind: 'teamDetail'
      graphData: SerializedGraph<CoauthorNodeAttrs, CoauthorEdgeAttrs>
      communities: CommunitySummary[]
      legends: { community: TeamLegendItem[]; org: TeamLegendItem[] }
      stats: TeamDetailGraphStats
    }
  | {
      id: number
      ok: true
      kind: 'teamSuperGraph'
      graphData: SerializedGraph<CoauthorNodeAttrs, CoauthorEdgeAttrs>
      defaultColorBy: 'topic' | 'org'
      legends: { topic: TeamLegendItem[]; org: TeamLegendItem[]; bridge: TeamLegendItem[] }
      stats: TeamSuperGraphStats
    }
  | { id: number; ok: false; error: string }

let sharedWorker: Worker | null = null
let workerFailed = false
let nextReqId = 0
const pending = new Map<
  number,
  { resolve: (value: WorkerResponse) => void; reject: (err: unknown) => void }
>()

function getWorker(): Worker | null {
  if (workerFailed || typeof Worker === 'undefined') return null
  if (!sharedWorker) {
    try {
      sharedWorker = new Worker(new URL('./graph-layout.worker.ts', import.meta.url), {
        type: 'module',
      })
      sharedWorker.onmessage = (event: MessageEvent<WorkerResponse>) => {
        const msg = event.data
        const entry = pending.get(msg.id)
        if (!entry) return
        pending.delete(msg.id)
        if (msg.ok) {
          entry.resolve(msg)
        } else {
          entry.reject(new Error(msg.error))
        }
      }
      sharedWorker.onerror = (err) => {
        workerFailed = true
        for (const [, entry] of pending) {
          entry.reject(err)
        }
        pending.clear()
        sharedWorker?.terminate()
        sharedWorker = null
      }
    } catch {
      workerFailed = true
      return null
    }
  }
  return sharedWorker
}

export function disposeGraphWorker(): void {
  if (pending.size > 0) return
  sharedWorker?.terminate()
  sharedWorker = null
}

function hydrateGraph(
  data: SerializedGraph<CoauthorNodeAttrs, CoauthorEdgeAttrs>,
): CoauthorGraph {
  const graph: CoauthorGraph = new Graph<CoauthorNodeAttrs, CoauthorEdgeAttrs>({
    type: 'undirected',
    multi: false,
    allowSelfLoops: false,
  })
  graph.import(data)
  return graph
}

export function toPlainEgoInput(input: EgoPipelineInput): EgoPipelineInput {
  return {
    center: {
      id: input.center.id,
      name: input.center.name,
      affiliation: input.center.affiliation ?? null,
    },
    collaborators: input.collaborators.map((c) => ({
      id: c.id,
      name: c.name,
      affiliation: c.affiliation ?? null,
      collaboration_count: c.collaboration_count,
      latest_year: c.latest_year ?? null,
    })),
    edges: input.edges.map((e) => ({
      source_id: e.source_id,
      target_id: e.target_id,
      weight: e.weight,
    })),
    layoutMode: input.layoutMode,
    colorMode: input.colorMode,
  }
}

export function toPlainTeamDetailInput(input: TeamDetailPipelineInput): TeamDetailPipelineInput {
  return {
    teamTitle: input.teamTitle,
    nodes: input.nodes.map((n) => ({
      id: n.id,
      name: n.name,
      affiliation: n.affiliation ?? null,
      degree: n.degree,
      paper_count: n.paper_count,
      is_leader: n.is_leader,
      bridge_teams: (n.bridge_teams ?? []).map((b) => ({
        team_id: b.team_id,
        title: b.title,
        weight: b.weight,
      })),
    })),
    edges: input.edges.map((e) => ({
      source_id: e.source_id,
      target_id: e.target_id,
      weight: e.weight,
    })),
  }
}

export function toPlainTeamSuperGraphInput(
  input: TeamSuperGraphPipelineInput,
): TeamSuperGraphPipelineInput {
  return {
    resolvedDefaultColorBy: input.resolvedDefaultColorBy,
    viewport: input.viewport
      ? { width: input.viewport.width, height: input.viewport.height }
      : undefined,
    teams: input.teams.map((t) => ({
      team_id: t.team_id,
      title: t.title,
      member_count: t.member_count,
      paper_count: t.paper_count,
      bridge_degree: t.bridge_degree,
      primary_topic: t.primary_topic ? { id: t.primary_topic.id, name: t.primary_topic.name } : null,
      primary_org: t.primary_org ? { id: t.primary_org.id, name: t.primary_org.name } : null,
      leaders: (t.leaders ?? []).map((l) => ({
        scholar_id: l.scholar_id,
        name: l.name,
        affiliation: l.affiliation ?? null,
        paper_count: l.paper_count,
        internal_degree: l.internal_degree,
      })),
      x: t.x,
      y: t.y,
    })),
    edges: input.edges.map((e) => ({
      source_team_id: e.source_team_id,
      target_team_id: e.target_team_id,
      weight: e.weight,
      in_backbone: e.in_backbone,
    })),
  }
}

function dispatchToWorker(
  worker: Worker,
  id: number,
  message:
    | { id: number; kind: 'ego'; input: EgoPipelineInput }
    | { id: number; kind: 'teamDetail'; input: TeamDetailPipelineInput }
    | { id: number; kind: 'teamSuperGraph'; input: TeamSuperGraphPipelineInput },
): Promise<WorkerResponse> {
  return new Promise<WorkerResponse>((resolve, reject) => {
    pending.set(id, { resolve, reject })
    try {
      worker.postMessage(message)
    } catch (err) {
      pending.delete(id)
      reject(err)
    }
  })
}

export async function buildEgoGraphAsync(input: EgoPipelineInput): Promise<EgoGraphResult> {
  const plain = toPlainEgoInput(input)
  const worker = getWorker()
  if (worker) {
    const id = ++nextReqId
    try {
      const res = await dispatchToWorker(worker, id, { id, kind: 'ego', input: plain })
      if (res.ok && res.kind === 'ego') {
        return {
          graph: hydrateGraph(res.graphData),
          communities: res.communities,
          stats: res.stats,
        }
      }
    } catch {
      // Graceful fallback to dynamically loaded synchronous layout if worker cannot run
    }
  }
  const { buildEgoGraph } = await import('./graph-pipeline.ts')
  return buildEgoGraph(plain)
}

export async function buildTeamDetailGraphAsync(
  input: TeamDetailPipelineInput,
): Promise<TeamDetailGraphResult> {
  const plain = toPlainTeamDetailInput(input)
  const worker = getWorker()
  if (worker) {
    const id = ++nextReqId
    try {
      const res = await dispatchToWorker(worker, id, { id, kind: 'teamDetail', input: plain })
      if (res.ok && res.kind === 'teamDetail') {
        return {
          graph: hydrateGraph(res.graphData),
          communities: res.communities,
          legends: res.legends,
          stats: res.stats,
        }
      }
    } catch {
      // Graceful fallback to dynamically loaded synchronous layout if worker cannot run
    }
  }
  const { buildTeamDetailGraph } = await import('./graph-pipeline.ts')
  return buildTeamDetailGraph(plain)
}

export async function buildTeamSuperGraphAsync(
  input: TeamSuperGraphPipelineInput,
): Promise<TeamSuperGraphResult> {
  const plain = toPlainTeamSuperGraphInput(input)
  if (plain.teams.length <= SUPERGRAPH_WORKER_THRESHOLD) {
    return buildTeamSuperGraph(plain)
  }
  const worker = getWorker()
  if (worker) {
    const id = ++nextReqId
    try {
      const res = await dispatchToWorker(worker, id, { id, kind: 'teamSuperGraph', input: plain })
      if (res.ok && res.kind === 'teamSuperGraph') {
        return {
          graph: hydrateGraph(res.graphData),
          defaultColorBy: res.defaultColorBy,
          legends: res.legends,
          stats: res.stats,
        }
      }
    } catch {
      // Graceful fallback to lightweight main-thread super-graph builder
    }
  }
  return buildTeamSuperGraph(plain)
}
