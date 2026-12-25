import Graph from 'graphology'
import type { SerializedGraph } from 'graphology-types'
import {
  buildEgoGraph,
  buildTeamDetailGraph,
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
} from './graph-pipeline.ts'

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

function dispatchToWorker(
  worker: Worker,
  id: number,
  message: { id: number; kind: 'ego'; input: EgoPipelineInput } | { id: number; kind: 'teamDetail'; input: TeamDetailPipelineInput },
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
  if (!worker) return buildEgoGraph(plain)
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
    // Graceful fallback to synchronous layout if worker cannot run
  }
  return buildEgoGraph(plain)
}

export async function buildTeamDetailGraphAsync(
  input: TeamDetailPipelineInput,
): Promise<TeamDetailGraphResult> {
  const plain = toPlainTeamDetailInput(input)
  const worker = getWorker()
  if (!worker) return buildTeamDetailGraph(plain)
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
    // Graceful fallback to synchronous layout if worker cannot run
  }
  return buildTeamDetailGraph(plain)
}
