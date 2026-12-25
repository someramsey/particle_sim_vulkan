import "../particle";
import "../grid";

[vk::constant_id(0)]
const uint CELL_CAPACITY;

struct PushConstants
{
    float deltaTime;
    float2 clickPosition;
    float radius;
    float force; // positive attracts, negative repels

    int cellReach;

    GridParams grid;
};

[[vk::push_constant]]
ConstantBuffer<PushConstants, ScalarDataLayout> params;

[[vk::binding(2, 0)]]
RWStructuredBuffer<Particle, ScalarDataLayout> particlesOutput;
[[vk::binding(3, 0)]]
StructuredBuffer<uint, ScalarDataLayout> cellPopulationOutput;

uint queryPopulationOfCell(CellIndex cellIndex)
{
    return min(cellPopulationOutput[cellIndex.value], CELL_CAPACITY);
}

[shader("compute")]
[numthreads(CELL_CAPACITY, 1, 1)]
void main(uint3 groupId: SV_GroupID, uint3 groupThreadId: SV_GroupThreadID)
{
    CellCoordinate clickedCellCoordinate = CellCoordinate.worldPositionToCellCoordinate(params.grid, params.clickPosition);

    int span = 2 * params.cellReach + 1;
    int2 offset = int2(int(groupId.x) % span, int(groupId.x) / span) - int2(params.cellReach);

    WrappedCellCoordinate wrappedCell = WrappedCellCoordinate.wrap(params.grid, clickedCellCoordinate.add(offset));
    CellIndex cellIndex = CellIndex.cellCoordinateToCellIndex(params.grid, wrappedCell.coordinate);

    uint slotInCell = groupThreadId.x;
    if (slotInCell >= queryPopulationOfCell(cellIndex))
        return;

    GridSlotIndex slot = GridSlotIndex.fromCellIndexAndSlotIndexInCell(params.grid, CELL_CAPACITY, cellIndex, slotInCell);
    Particle particle = slot.retrieve(particlesOutput);

    float2 delta = wrappedCell.unwrapWorldPosition(particle.position) - params.clickPosition;
    float distanceSq = dot(delta, delta);

    if (distanceSq >= params.radius * params.radius || distanceSq <= 0.0)
        return;

    float distance = sqrt(distanceSq);
    float closeness = 1.0 - distance / params.radius;
    float2 towardClick = -delta / distance;

    particle.velocity += towardClick * (params.force * closeness * params.deltaTime);
    particlesOutput[slot.value] = particle;
}
