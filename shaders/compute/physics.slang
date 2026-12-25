import "../particle";
import "../utils/math";
import "../grid";

static const float DAMPING = 0.995;
static const float PARTICLE_MASS = 1.0;
static const float MOMENT_OF_INERTIA = 0.5;
static const float CELL_INNER_FRACTION = 0.999;

[vk::constant_id(0)]
const uint CELL_CAPACITY;

struct PushConstants
{
    float deltaTime;

    uint particleTypeAmount;
    uint particlePoleAmount;

    float poleForcesOuterRange;
    float poleForcesInnerRange;

    float bodyRadius;
    float bodyRepulsionStrength;
    float bodyRepulsionFalloffScale;  // 1 / (maxreach^2 − minreach^2)
    float bodyRepulsionFalloffOffset; // maxreach^2 * bodyRepulsionFalloffScale
    // despite how much i despise aligned comments my formatter is more stubborn than me..

    GridParams grid;
};
typealias PoleOffsets = float2[MAX_PARTICLE_POLES];

[[vk::push_constant]]
ConstantBuffer<PushConstants, ScalarDataLayout> params;

[[vk::binding(0, 0)]]
RWStructuredBuffer<uint, ScalarDataLayout> cellMigrations;
[[vk::binding(1, 0)]]
RWStructuredBuffer<float, ScalarDataLayout> poleInteractionForceMatrix;
[[vk::binding(2, 0)]]
ConstantBuffer<PoleOffsets, ScalarDataLayout> poleOffsets;

[[vk::binding(0, 1)]]
StructuredBuffer<Particle, ScalarDataLayout> particlesInput;
[[vk::binding(1, 1)]]
StructuredBuffer<uint, ScalarDataLayout> cellPopulationInput;
[[vk::binding(2, 1)]]
RWStructuredBuffer<Particle, ScalarDataLayout> particlesOutput;
[[vk::binding(3, 1)]]
RWStructuredBuffer<uint, ScalarDataLayout> cellPopulationOutput;

struct ForceAndTorque
{
    float2 force = float2(0.0);
    float torque = 0.0;

    [mutating]
    void accumulate(ForceAndTorque other)
    {
        force += other.force;
        torque += other.torque;
    }
};

float maxInteractionRange()
{
    return params.poleForcesOuterRange + 2.0 * params.bodyRadius;
}

float2 clampToCell(float2 position, CellCoordinate cell)
{
    float2 cellMin = float2(cell.value) * params.grid.cellWorldSize;
    float2 cellMax = cellMin + params.grid.cellWorldSize * CELL_INNER_FRACTION;
    return clamp(position, cellMin, cellMax);
}

uint queryPopulationOfCell(CellIndex cellIndex)
{
    return min(cellPopulationInput[cellIndex.value], CELL_CAPACITY);
}

float queryPoleInteractionStrength(uint typeA, uint typeB, uint poleA, uint poleB)
{
    const uint poleAStride = MAX_PARTICLE_POLES; // aligned by poleB variants
    const uint typeBStride = MAX_PARTICLE_POLES * poleAStride;
    const uint typeAStride = params.particleTypeAmount * typeBStride;

    uint typeAOffset = typeA * typeAStride;
    uint typeBOffset = typeB * typeBStride;
    uint poleAOffset = poleA * poleAStride;

    uint index = typeAOffset + typeBOffset + poleAOffset + poleB;

    return poleInteractionForceMatrix[index];
}

PoleOffsets generatePoleWorldOffsets(float rotation)
{
    float sine, cosine;
    sincos(rotation, sine, cosine);

    PoleOffsets worldOffsets;

    for (uint pole = 0; pole < params.particlePoleAmount; pole++)
        worldOffsets[pole] = rotateFloat2(poleOffsets[pole], sine, cosine);

    return worldOffsets;
}

float2 handleBodyRepulsion(float2 selfToOther)
{
    float distanceSq = dot(selfToOther, selfToOther);
    float falloff = saturate(params.bodyRepulsionFalloffOffset - distanceSq * params.bodyRepulsionFalloffScale);
    return -params.bodyRepulsionStrength * falloff * selfToOther;
}

float2 handlePoleForces(float2 ownPole, float2 otherPole, float strength)
{
    float2 delta = otherPole - ownPole;
    float distanceSq = dot(delta, delta);
    float reach = params.poleForcesOuterRange;

    if (distanceSq >= reach * reach || distanceSq <= 0.0)
        return float2(0.0);

    float distance = sqrt(distanceSq);
    float2 direction = delta / distance;
    float closeness = 1.0 - distance / reach;

    if (strength >= 0.0)
    {
        float innerFade = saturate(distance / params.poleForcesInnerRange);
        float outerFade = closeness * closeness;

        return direction * (strength * outerFade * innerFade);
    }
    else
    {
        return direction * strength * closeness;
    }
}

ForceAndTorque handleInteractionWithParticle(Particle self, PoleOffsets selfPoleOffsets, Particle other, float2 otherCenter)
{
    ForceAndTorque result = ForceAndTorque();
    float range = maxInteractionRange();

    float2 selfToOther = otherCenter - self.position;

    if (dot(selfToOther, selfToOther) >= range * range)
        return result;

    result.force += handleBodyRepulsion(selfToOther);

    PoleOffsets otherPoleOffsets = generatePoleWorldOffsets(other.rotation);

    for (uint ownPole = 0; ownPole < params.particlePoleAmount; ownPole++)
    {
        float2 ownPoleOffset = selfPoleOffsets[ownPole];
        float2 ownPolePosition = self.position + ownPoleOffset;

        for (uint otherPole = 0; otherPole < params.particlePoleAmount; otherPole++)
        {
            float2 otherPolePosition = otherCenter + otherPoleOffsets[otherPole];
            float strength = queryPoleInteractionStrength(self.type, other.type, ownPole, otherPole);

            float2 pull = handlePoleForces(ownPolePosition, otherPolePosition, strength);
            result.force += pull;
            result.torque += cross2D(ownPoleOffset, pull);
        }
    }
    return result;
}

ForceAndTorque handleInteractionsWithinCell(GridSlotIndex ownSlot, Particle self, PoleOffsets selfPoleOffsets, WrappedCellCoordinate wrappedCell)
{
    ForceAndTorque total = ForceAndTorque();

    CellIndex cellIndex = CellIndex.cellCoordinateToCellIndex(params.grid, wrappedCell.coordinate);
    uint population = queryPopulationOfCell(cellIndex);

    for (uint slotInCell = 0; slotInCell < population; slotInCell++)
    {
        GridSlotIndex otherSlot = GridSlotIndex.fromCellIndexAndSlotIndexInCell(params.grid, CELL_CAPACITY, cellIndex, slotInCell);
        if (otherSlot.value == ownSlot.value)
            continue;

        Particle other = otherSlot.retrieve(particlesInput);
        ForceAndTorque interactionForce = handleInteractionWithParticle(self, selfPoleOffsets, other, wrappedCell.unwrapWorldPosition(other.position));
        total.accumulate(interactionForce);
    }
    return total;
}

bool cellInReach(int2 offset, float2 positionInCell, float maxInteractionRange)
{
    float cellSize = params.grid.cellWorldSize;

    float2 cellMin = float2(offset) * cellSize;
    float2 cellMax = cellMin + cellSize;

    float2 nearestPoint = clamp(positionInCell, cellMin, cellMax);
    float2 toNearest = nearestPoint - positionInCell;

    return dot(toNearest, toNearest) < maxInteractionRange * maxInteractionRange;
}

ForceAndTorque gatherForces(GridSlotIndex ownSlot, Particle self, CellCoordinate ownCell)
{
    float cellSize = params.grid.cellWorldSize;
    float2 positionInCell = self.position - float2(ownCell.value) * cellSize;
    float2 distanceToUpperEdge = float2(cellSize) - positionInCell;
    float range = maxInteractionRange();

    int2 minCellOffset = int2(
        positionInCell.x < range ? -1 : 0,
        positionInCell.y < range ? -1 : 0);

    int2 maxCellOffset = int2(
        distanceToUpperEdge.x < range ? 1 : 0,
        distanceToUpperEdge.y < range ? 1 : 0);

    ForceAndTorque total = ForceAndTorque();
    PoleOffsets selfPoleOffsets = generatePoleWorldOffsets(self.rotation);

    for (int dy = minCellOffset.y; dy <= maxCellOffset.y; dy++)
    {
        for (int dx = minCellOffset.x; dx <= maxCellOffset.x; dx++)
        {
            int2 offset = int2(dx, dy);

            if (!cellInReach(offset, positionInCell, range))
                continue;

            WrappedCellCoordinate neighbourCell = WrappedCellCoordinate.wrap(params.grid, CellCoordinate(ownCell.value + offset));
            total.accumulate(handleInteractionsWithinCell(ownSlot, self, selfPoleOffsets, neighbourCell));
        }
    }

    return total;
}

void integrate(inout Particle self, ForceAndTorque load)
{
    self.velocity = self.velocity + (load.force / PARTICLE_MASS) * params.deltaTime;

    float2 newPosition = float2(
        self.position.x + self.velocity.x * params.deltaTime,
        self.position.y + self.velocity.y * params.deltaTime);

    self.position = wrapPeriodic(newPosition, params.grid.gridWorldSize);

    self.angularVelocity = self.angularVelocity + (load.torque / MOMENT_OF_INERTIA) * params.deltaTime;
    self.rotation = wrapAngle(self.rotation + self.angularVelocity * params.deltaTime);
}

bool checkCellHasFreeSlots(CellIndex cellIndex)
{
    // ask how many particles wanna enter rn
    uint entryRank;
    InterlockedAdd(cellMigrations[cellIndex.value], 1, entryRank);

    // only as many as there were free slots may enter
    uint freeSlots = CELL_CAPACITY - queryPopulationOfCell(cellIndex);
    return entryRank < freeSlots;
}

CellIndex migrate(inout Particle particle, CellIndex ownCellIndex, CellCoordinate ownCell)
{
    CellCoordinate cellCoordinate = CellCoordinate.worldPositionToCellCoordinate(params.grid, particle.position);
    CellIndex cellIndex = CellIndex.cellCoordinateToCellIndex(params.grid, cellCoordinate);

    if (cellIndex.value != ownCellIndex.value && !checkCellHasFreeSlots(cellIndex))
    {
        particle.position = clampToCell(particle.position, ownCell);
        return ownCellIndex;
    }

    return cellIndex;
}

void pushParticleIntoCell(Particle particle, CellIndex cellIndex)
{
    uint claimedSlotInCell;
    InterlockedAdd(cellPopulationOutput[cellIndex.value], 1, claimedSlotInCell);

    GridSlotIndex slot = GridSlotIndex.fromCellIndexAndSlotIndexInCell(params.grid, CELL_CAPACITY, cellIndex, claimedSlotInCell);
    particlesOutput[slot.value] = particle;
}

[shader("compute")]
[numthreads(CELL_CAPACITY, 1, 1)]
void main(uint3 groupId: SV_GroupID, uint3 groupThreadId: SV_GroupThreadID)
{
    CellIndex currentCellIndex = CellIndex(groupId.x);
    uint slotIndexInCell = groupThreadId.x;

    if (slotIndexInCell >= queryPopulationOfCell(currentCellIndex))
        return;

    GridSlotIndex ownSlot = GridSlotIndex.fromCellIndexAndSlotIndexInCell(params.grid, CELL_CAPACITY, currentCellIndex, slotIndexInCell);

    Particle self = ownSlot.retrieve(particlesInput);
    CellCoordinate ownCell = CellCoordinate.cellIndexToCellCoordinate(params.grid, currentCellIndex.value);

    ForceAndTorque load = gatherForces(ownSlot, self, ownCell);

    integrate(self, load);

    self.velocity *= DAMPING;
    self.angularVelocity *= DAMPING;

    CellIndex targetCellIndex = migrate(self, currentCellIndex, ownCell);
    pushParticleIntoCell(self, targetCellIndex);
}
