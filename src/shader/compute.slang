import common;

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

[[vk::binding(0, 0)]]
StructuredBuffer<Particle> inputParticles;
[[vk::binding(1, 0)]]
StructuredBuffer<uint> inputCounts;
[[vk::binding(2, 0)]]
RWStructuredBuffer<Particle> outputParticles;
[[vk::binding(3, 0)]]
RWStructuredBuffer<uint> outputCounts;
[[vk::binding(4, 0)]]
RWStructuredBuffer<uint> arrivalCounts;

static const float REPULSION = 400.0;
static const float DAMPING = 0.995;
static const float MAX_STEP_FRACTION = 150;
static const float WALL_MARGIN = 0.001;

uint populationOf(uint cellIndex)
{
    return min(inputCounts[cellIndex], params.cellCapacity);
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

    Particle self = inputParticles[slotIndex];

    int gridLength = int(params.gridLength);
    int2 ownCell = int2(ownCellIndex % params.gridLength, ownCellIndex / params.gridLength);
    float worldSize = float(gridLength) * params.cellSize;

    float2 totalForce = float2(100.0, 0.0);

    for (int cellOffsetY = -1; cellOffsetY <= 1; cellOffsetY++)
    {
        for (int cellOffsetX = -1; cellOffsetX <= 1; cellOffsetX++)
        {
            int2 unwrappedNeighbourCell = ownCell + int2(cellOffsetX, cellOffsetY);

            int2 wrapCount = int2(0, 0);
            if (unwrappedNeighbourCell.x < 0)
                wrapCount.x = -1;
            if (unwrappedNeighbourCell.x >= gridLength)
                wrapCount.x = 1;
            if (unwrappedNeighbourCell.y < 0)
                wrapCount.y = -1;
            if (unwrappedNeighbourCell.y >= gridLength)
                wrapCount.y = 1;

            int2 neighbourCell = unwrappedNeighbourCell - wrapCount * gridLength;
            float2 seamShift = float2(wrapCount) * worldSize;

            uint neighbourCellIndex = cellIndexOf(neighbourCell);
            uint neighbourPopulation = populationOf(neighbourCellIndex);
            uint neighbourFirstSlot = neighbourCellIndex * params.cellCapacity;

            for (uint neighbourSlotInCell = 0; neighbourSlotInCell < neighbourPopulation; neighbourSlotInCell++)
            {
                uint otherSlotIndex = neighbourFirstSlot + neighbourSlotInCell;
                if (otherSlotIndex == slotIndex)
                    continue;

                Particle other = inputParticles[otherSlotIndex];

                float2 vectorToOther = (other.position + seamShift) - self.position;
                float distanceToOther = length(vectorToOther);

                if (distanceToOther > 0.0 && distanceToOther < params.interactionRadius)
                {
                    float repulsionStrength = REPULSION * (1.0 - distanceToOther / params.interactionRadius);
                    totalForce -= (vectorToOther / distanceToOther) * repulsionStrength;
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
        uint arrivalTicket;
        InterlockedAdd(arrivalCounts[newCellIndex], 1, arrivalTicket);

        uint freeSlotsAtStepStart = params.cellCapacity - populationOf(newCellIndex);
        if (arrivalTicket >= freeSlotsAtStepStart)
        {
            float2 ownCellMin = float2(ownCell) * params.cellSize;
            float2 ownCellMax = ownCellMin + params.cellSize * 0.999;
            newPosition = clamp(newPosition, ownCellMin, ownCellMax);
            newCellIndex = ownCellIndex;
        }
    }

    uint claimedSlot;
    InterlockedAdd(outputCounts[newCellIndex], 1, claimedSlot);

    Particle result;
    result.position = newPosition;
    result.velocity = newVelocity;
    outputParticles[newCellIndex * params.cellCapacity + claimedSlot] = result;
}
