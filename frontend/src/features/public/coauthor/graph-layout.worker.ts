import {
  buildTeamSuperGraph,
  type TeamSuperGraphPipelineInput,
} from './graph-core'
import {
  buildEgoGraph,
  buildTeamDetailGraph,
  type EgoPipelineInput,
  type TeamDetailPipelineInput,
} from './graph-pipeline'

type WorkerRequest =
  | { id: number; kind: 'ego'; input: EgoPipelineInput }
  | { id: number; kind: 'teamDetail'; input: TeamDetailPipelineInput }
  | { id: number; kind: 'teamSuperGraph'; input: TeamSuperGraphPipelineInput }

self.onmessage = (event: MessageEvent<WorkerRequest>) => {
  const req = event.data
  try {
    if (req.kind === 'ego') {
      const built = buildEgoGraph(req.input)
      self.postMessage({
        id: req.id,
        ok: true,
        kind: 'ego',
        graphData: built.graph.export(),
        communities: built.communities,
        stats: built.stats,
      })
      return
    }
    if (req.kind === 'teamSuperGraph') {
      const built = buildTeamSuperGraph(req.input)
      self.postMessage({
        id: req.id,
        ok: true,
        kind: 'teamSuperGraph',
        graphData: built.graph.export(),
        defaultColorBy: built.defaultColorBy,
        legends: built.legends,
        stats: built.stats,
      })
      return
    }
    const built = buildTeamDetailGraph(req.input)
    self.postMessage({
      id: req.id,
      ok: true,
      kind: 'teamDetail',
      graphData: built.graph.export(),
      communities: built.communities,
      legends: built.legends,
      stats: built.stats,
    })
  } catch (err) {
    self.postMessage({
      id: req.id,
      ok: false,
      error: err instanceof Error ? err.message : String(err),
    })
  }
}
