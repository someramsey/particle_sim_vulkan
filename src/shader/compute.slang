import particle;

static const float DAMPING = 0.995;
static const float PARTICLE_MASS = 1.0;
static const float MOMENT_OF_INERTIA = 0.5;
static const float CENTER_REPULSION_RADIUS_IN_PARTICLE_RADII = 2;
static const float CELL_INNER_FRACTION = 0.999;
static const uint PARTICLE_POLES = 2; // must match cpu
static const uint CELL_CAPACITY = 96; // must match cpu
static const float PI = 3.14159265;
static const float TWO_PI = 6.28318531;

struct PushConstants
{
    float deltaTime;

    uint particleTypeAmount;
    float particleBodyRadius;
    float particlePolesInteractionRange;
    float bodyRepulsionStrength;

    float cellWidth;
    float gridWidth;
    uint gridCells;
};

[[vk::push_constant]]
ConstantBuffer<PushConstants, ScalarDataLayout> params;

[[vk::binding(0, 1)]]
StructuredBuffer<Particle, ScalarDataLayout> particlesInput;
[[vk::binding(1, 1)]]
StructuredBuffer<uint, ScalarDataLayout> cellPopulationInput;
[[vk::binding(2, 1)]]
RWStructuredBuffer<Particle, ScalarDataLayout> particlesOutput;
[[vk::binding(3, 1)]]
RWStructuredBuffer<uint, ScalarDataLayout> cellPopulationOutput;

[[vk::binding(0, 0)]]
RWStructuredBuffer<uint, ScalarDataLayout> cellMigrations;
[[vk::binding(1, 0)]]
RWStructuredBuffer<float, ScalarDataLayout> poleInteractionForceMatrix;
[[vk::binding(2, 0)]]
ConstantBuffer<float2[PARTICLE_POLES], ScalarDataLayout> poleOffsets;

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

typealias PoleOffsets = float2[PARTICLE_POLES];

struct WrappedCell
{
    int2 coordinate;
    float2 seamShift;
};

float2 rotate(float2 v, float sine, float cosine)
{
    return float2(cosine * v.x - sine * v.y, sine * v.x + cosine * v.y);
}

float cross2D(float2 a, float2 b)
{
    return a.x * b.y - a.y * b.x;
}

float wrapPeriodic(float value, float period)
{
    return value - period * floor(value / period);
}

float wrapAngle(float angle)
{
    return wrapPeriodic(angle + PI, TWO_PI) - PI;
}

float2 wrapWorldPosition(float2 worldPosition)
{
    return float2(
        wrapPeriodic(worldPosition.x, params.gridWidth),
        wrapPeriodic(worldPosition.y, params.gridWidth));
}

float maxInteractionRange()
{
    return params.particlePolesInteractionRange + 2.0 * params.particleBodyRadius;
}

float centerRepulsionRadius()
{
    return CENTER_REPULSION_RADIUS_IN_PARTICLE_RADII * params.particleBodyRadius;
}

uint cellIndexOfSlot(uint slotIndex)
{
    return slotIndex / CELL_CAPACITY;
}

uint slotIndexOf(uint cellIndex, uint slotInCell)
{
    return cellIndex * CELL_CAPACITY + slotInCell;
}

uint cellIndexOf(int2 cellCoordinate)
{
    return uint(cellCoordinate.y) * params.gridCells + uint(cellCoordinate.x);
}

int2 cellCoordinateOf(uint cellIndex)
{
    return int2(cellIndex % params.gridCells, cellIndex / params.gridCells);
}

int2 cellCoordinateOfPosition(float2 position)
{
    int2 coordinate = int2(position / params.cellWidth);
    return clamp(coordinate, int2(0, 0), int2(int(params.gridCells) - 1));
}

float2 clampToCell(float2 position, int2 cell)
{
    float2 cellMin = float2(cell) * params.cellWidth;
    float2 cellMax = cellMin + params.cellWidth * CELL_INNER_FRACTION;
    return clamp(position, cellMin, cellMax);
}

uint queryPopulationOfCell(uint cellIndex)
{
    return min(cellPopulationInput[cellIndex], CELL_CAPACITY);
}

float queryPoleInteractionStrength(uint typeA, uint typeB, uint poleA, uint poleB)
{
    const uint poleAStride = PARTICLE_POLES; // aligned by poleB variants
    const uint typeBStride = PARTICLE_POLES * poleAStride;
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

    [unroll]
    for (uint pole = 0; pole < PARTICLE_POLES; pole++)
        worldOffsets[pole] = rotate(poleOffsets[pole], sine, cosine);

    return worldOffsets;
}

float2 centerRepulsion(float2 selfToOther)
{
    float radius = centerRepulsionRadius();
    float distanceSq = dot(selfToOther, selfToOther);
    if (distanceSq <= 0.0 || distanceSq >= radius * radius)
        return float2(0.0);

    float distance = sqrt(distanceSq);
    float closeness = 1.0 - distance / radius;
    return -(selfToOther / distance) * (params.bodyRepulsionStrength * closeness);
}

float2 polePull(float2 ownPole, float2 otherPole, float strength)
{
    float2 delta = otherPole - ownPole;
    float distanceSq = dot(delta, delta);
    float reach = params.particlePolesInteractionRange;
    if (distanceSq >= reach * reach)
        return float2(0.0);

    float distance = sqrt(distanceSq);
    float closeness = 1.0 - distance / reach;

    if (distanceSq <= 0.0)
        return float2(0.0);

    if (strength >= 0.0)
        return delta * (strength * closeness * closeness);
    else
        return (delta / distance) * (strength * closeness);
}

ForceAndTorque interactionWith(Particle self, PoleOffsets selfPoleOffsets, Particle other, float2 otherCenter)
{
    ForceAndTorque result = ForceAndTorque();
    float range = maxInteractionRange();

    float2 selfToOther = otherCenter - self.position;

    if (dot(selfToOther, selfToOther) >= range * range)
        return result;

    result.force += centerRepulsion(selfToOther);

    PoleOffsets otherPoleOffsets = generatePoleWorldOffsets(other.rotation);

    [unroll]
    for (uint ownPole = 0; ownPole < PARTICLE_POLES; ownPole++)
    {
        float2 ownPoleOffset = selfPoleOffsets[ownPole];
        float2 ownPolePosition = self.position + ownPoleOffset;

        [unroll]
        for (uint otherPole = 0; otherPole < PARTICLE_POLES; otherPole++)
        {
            float2 otherPolePosition = otherCenter + otherPoleOffsets[otherPole];
            float strength = queryPoleInteractionStrength(self.type, other.type, ownPole, otherPole);

            float2 pull = polePull(ownPolePosition, otherPolePosition, strength);
            result.force += pull;
            result.torque += cross2D(ownPoleOffset, pull);
        }
    }
    return result;
}

bool diagonalCellInReach(int2 offset, float2 positionInCell, float maxInteractionRange)
{
    float2 nearestCorner = float2(
        offset.x > 0 ? params.cellWidth : 0.0,
        offset.y > 0 ? params.cellWidth : 0.0);
    float2 toCorner = nearestCorner - positionInCell;
    return dot(toCorner, toCorner) < maxInteractionRange * maxInteractionRange;
}

int wrapCellAxis(int axisCell)
{
    int length = int(params.gridCells);
    return (axisCell + length) % length;
}

float seamShiftOfAxis(int axisCell)
{
    if (axisCell < 0)
        return -params.gridWidth;
    if (axisCell >= int(params.gridCells))
        return params.gridWidth;
    return 0.0;
}

WrappedCell wrapCell(int2 cell)
{
    WrappedCell wrapped;
    wrapped.coordinate = int2(wrapCellAxis(cell.x), wrapCellAxis(cell.y));
    wrapped.seamShift = float2(seamShiftOfAxis(cell.x), seamShiftOfAxis(cell.y));
    return wrapped;
}

ForceAndTorque interactionWithCell(uint selfSlot, Particle self, PoleOffsets selfPoleOffsets, WrappedCell cell)
{
    ForceAndTorque total = ForceAndTorque();

    uint cellIndex = cellIndexOf(cell.coordinate);
    uint population = queryPopulationOfCell(cellIndex);

    for (uint slotInCell = 0; slotInCell < population; slotInCell++)
    {
        uint otherSlot = slotIndexOf(cellIndex, slotInCell);
        if (otherSlot == selfSlot)
            continue;

        Particle other = particlesInput[otherSlot];
        ForceAndTorque interactionForce = interactionWith(self, selfPoleOffsets, other, other.position + cell.seamShift);
        total.accumulate(interactionForce);
    }
    return total;
}

ForceAndTorque gatherForces(uint absoluteSlot, Particle self, int2 ownCellCoordinate)
{
    float2 positionInCell = self.position - float2(ownCellCoordinate) * params.cellWidth;
    float2 distanceToUpperEdge = float2(params.cellWidth) - positionInCell;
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
            bool isDiagonal = offset.x != 0 && offset.y != 0;
            if (isDiagonal && !diagonalCellInReach(offset, positionInCell, range))
                continue;

            WrappedCell neighbour = wrapCell(ownCellCoordinate + offset);
            total.accumulate(interactionWithCell(absoluteSlot, self, selfPoleOffsets, neighbour));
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

    self.position = wrapWorldPosition(newPosition);

    self.angularVelocity = self.angularVelocity + (load.torque / MOMENT_OF_INERTIA) * params.deltaTime;
    self.rotation = wrapAngle(self.rotation + self.angularVelocity * params.deltaTime);
}

bool checkCellHasFreeSlots(uint cellIndex)
{
    // entering particles ask their order
    uint entryRank;
    InterlockedAdd(cellMigrations[cellIndex], 1, entryRank);

    // only as many as there were free slots may enter
    uint freeSlots = CELL_CAPACITY - queryPopulationOfCell(cellIndex);
    return entryRank < freeSlots;
}

uint migrate(inout Particle particle, uint ownCellIndex, int2 ownCell)
{
    uint cellIndex = cellIndexOf(cellCoordinateOfPosition(particle.position));

    if (cellIndex != ownCellIndex && !checkCellHasFreeSlots(cellIndex))
    {
        particle.position = clampToCell(particle.position, ownCell);
        return ownCellIndex;
    }

    return cellIndex;
}

void pushParticleIntoCell(Particle particle, uint cellIndex)
{
    uint claimedSlot;
    InterlockedAdd(cellPopulationOutput[cellIndex], 1, claimedSlot);
    particlesOutput[slotIndexOf(cellIndex, claimedSlot)] = particle;
}

[shader("compute")]
[numthreads(CELL_CAPACITY, 1, 1)]
void main(uint3 groupId: SV_GroupID, uint3 groupThreadId: SV_GroupThreadID)
{
    uint currentCellIndex = groupId.x;
    uint slotInCell = groupThreadId.x;

    if (slotInCell >= queryPopulationOfCell(currentCellIndex))
        return;

    uint absoluteSlot = currentCellIndex * CELL_CAPACITY + slotInCell;

    Particle self = particlesInput[absoluteSlot];
    int2 ownCellCoordinate = cellCoordinateOf(currentCellIndex);

    ForceAndTorque load = gatherForces(absoluteSlot, self, ownCellCoordinate);

    integrate(self, load);

    self.velocity *= DAMPING;
    self.angularVelocity *= DAMPING;

    uint cellIndex = migrate(self, currentCellIndex, ownCellCoordinate);
    pushParticleIntoCell(self, cellIndex);
}
