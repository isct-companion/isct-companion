package app.isctcompanion.features.map

import app.isctcompanion.core.CampusMapScene

/** A whole overview revision ready to project. The data hash and floor identify
 * the room paths and label anchors; selection changes only their overlay. */
internal class StackScene private constructor(
    val scene: CampusMapScene,
    val plan: StackFloorPlan?,
    val selection: StackFloorPlan.Selection?,
) {
    fun sameFloor(other: CampusMapScene) =
        scene.dataHash == other.dataHash && scene.levelId == other.levelId && scene.page == other.page

    companion object {
        fun prepare(scene: CampusMapScene, previous: StackScene?): StackScene {
            val floor = scene.levels.firstOrNull { it.plan != null }
            val content = floor?.plan ?: return StackScene(scene, null, null)
            val last = previous?.takeIf { it.sameFloor(scene) }
            val plan = last?.plan ?: StackFloorPlan(content, floor.outline)
            return StackScene(scene, plan, plan.select(content, last?.selection))
        }
    }
}
