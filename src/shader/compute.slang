import particle;

struct PushConstants
{
    float deltaTime;
    float cellSize;
    float interactionRadius;
    uint gridLength;
    uint cellCapacity;
};

[[vk::push_constant]]
PushConstants params;

[[vk::binding(0, 1)]]
StructuredBuffer<Particle> particlesInput;
[[vk::binding(1, 1)]]
StructuredBuffer<uint> cellPopulationInput;

[[vk::binding(2, 1)]]
RWStructuredBuffer<Particle> particlesOutput;
[[vk::binding(3, 1)]]
RWStructuredBuffer<uint> cellPopulationOutput;

[[vk::binding(0, 0)]]
RWStructuredBuffer<uint> cellMigrations;

static const float REPULSION = 400.0;
static const float DAMPING = 0.995;
static const float MAX_STEP_FRACTION = 150;

uint populationOf(uint cellIndex)
{
    return min(cellPopulationInput[cellIndex], params.cellCapacity);
}

uint cellIndexOf(int2 cellCoordinate)
{
    return uint(cellCoordinate.y) * params.gridLength + uint(cellCoordinate.x);
}

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 dispatchThreadId: SV_DispatchThreadID)
{
    uint slotIndex = dispatchThreadId.x;
    uint totalCellCount = params.gridLength * params.gridLength;
    if (slotIndex >= totalCellCount * params.cellCapacity)
        return;

    uint ownCellIndex = slotIndex / params.cellCapacity;
    uint ownSlotInCell = slotIndex % params.cellCapacity;
    if (ownSlotInCell >= populationOf(ownCellIndex))
        return;

    Particle self = particlesInput[slotIndex];

    int gridLength = int(params.gridLength);
    int2 ownCell = int2(ownCellIndex % params.gridLength, ownCellIndex / params.gridLength);
    float worldSize = float(gridLength) * params.cellSize;
    float invRadius = 1.0 / params.interactionRadius;
    float radiusSq = params.interactionRadius * params.interactionRadius;

    float2 totalForce = float2(0.0, 0.0);

    [unroll]
    for (int dy = -1; dy <= 1; dy++)
    {
        [unroll]
        for (int dx = -1; dx <= 1; dx++)
        {
            int2 neighbourCell = ownCell + int2(dx, dy);
            float2 seamShift = float2(0.0, 0.0);

            if (neighbourCell.x < 0)
            {
                neighbourCell.x += gridLength;
                seamShift.x = -worldSize;
            }
            else if (neighbourCell.x >= gridLength)
            {
                neighbourCell.x -= gridLength;
                seamShift.x = worldSize;
            }
            if (neighbourCell.y < 0)
            {
                neighbourCell.y += gridLength;
                seamShift.y = -worldSize;
            }
            else if (neighbourCell.y >= gridLength)
            {
                neighbourCell.y -= gridLength;
                seamShift.y = worldSize;
            }

            uint neighbourCellIndex = cellIndexOf(neighbourCell);
            uint neighbourPopulation = populationOf(neighbourCellIndex);
            uint neighbourFirstSlot = neighbourCellIndex * params.cellCapacity;

            for (uint s = 0; s < neighbourPopulation; s++)
            {
                uint otherSlotIndex = neighbourFirstSlot + s;
                if (otherSlotIndex == slotIndex)
                    continue;

                Particle other = particlesInput[otherSlotIndex];
                float2 toOther = (other.position + seamShift) - self.position;
                float distanceSq = dot(toOther, toOther);

                if (distanceSq > 0.0 && distanceSq < radiusSq)
                {
                    float distance = sqrt(distanceSq);
                    float strength = REPULSION * (1.0 - distance * invRadius);
                    totalForce -= (toOther / distance) * strength;
                }
            }
        }
    }

    float2 newVelocity = (self.velocity + totalForce * params.deltaTime) * DAMPING;
    float2 displacement = newVelocity * params.deltaTime;

    float maxDisplacement = MAX_STEP_FRACTION * params.interactionRadius;
    float displacementLength = length(displacement);
    if (displacementLength > maxDisplacement)
    {
        float scale = maxDisplacement / displacementLength;
        displacement *= scale;
        newVelocity *= scale;
    }

    float2 newPosition = self.position + displacement;

    if (newPosition.x < 0.0)
        newPosition.x += worldSize;
    if (newPosition.y < 0.0)
        newPosition.y += worldSize;
    if (newPosition.x >= worldSize)
        newPosition.x -= worldSize;
    if (newPosition.y >= worldSize)
        newPosition.y -= worldSize;

    int2 newCell = int2(newPosition / params.cellSize);
    newCell = clamp(newCell, int2(0, 0), int2(gridLength - 1, gridLength - 1));
    uint newCellIndex = cellIndexOf(newCell);

    if (newCellIndex != ownCellIndex)
    {
        uint entryRank;
        InterlockedAdd(cellMigrations[newCellIndex], 1, entryRank);

        uint freeSlotsAtStepStart = params.cellCapacity - populationOf(newCellIndex);
        if (entryRank >= freeSlotsAtStepStart)
        {
            float2 ownCellMin = float2(ownCell) * params.cellSize;
            float2 ownCellMax = ownCellMin + params.cellSize * 0.999;
            newPosition = clamp(newPosition, ownCellMin, ownCellMax);
            newCellIndex = ownCellIndex;
        }
    }

    uint claimedSlot;
    InterlockedAdd(cellPopulationOutput[newCellIndex], 1, claimedSlot);

    Particle result;
    result.position = newPosition;
    result.velocity = newVelocity;
    particlesOutput[newCellIndex * params.cellCapacity + claimedSlot] = result;
}
