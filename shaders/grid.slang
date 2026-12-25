import "utils/math";
import "./particle";

struct GridParams
{
    float cellWorldSize;
    float gridWorldSize;
    uint gridLength;
}

struct CellIndex
{
    uint value;

    static CellIndex cellCoordinateToCellIndex(GridParams gridParams, CellCoordinate coordinate)
    {
        return CellIndex(coordinate.value.y * gridParams.gridLength + coordinate.value.x);
    }
}

struct CellCoordinate
{
    int2 value;

    static CellCoordinate worldPositionToCellCoordinate(GridParams gridParams, float2 worldPosition)
    {
        return CellCoordinate(min(int2(worldPosition / gridParams.cellWorldSize), int2(gridParams.gridLength - 1)));
    }

    static CellCoordinate cellIndexToCellCoordinate(GridParams gridParams, uint cellIndex)
    {
        return CellCoordinate(int2(cellIndex % gridParams.gridLength, cellIndex / gridParams.gridLength));
    }

    CellCoordinate add(CellCoordinate other)
    {
        return CellCoordinate(this.value + other.value);
    }

    CellCoordinate add(int2 other)
    {
        return CellCoordinate(this.value + other);
    }
}

struct WrappedCellCoordinate
{
    CellCoordinate coordinate;
    float2 wrapOffset;

    float2 unwrapWorldPosition(float2 worldPosition)
    {
        return worldPosition + wrapOffset;
    }

    static WrappedCellCoordinate wrap(GridParams gridParams, CellCoordinate cellCoordinate)
    {
        WrappedCellCoordinate wrapped;

        wrapAxis(gridParams, cellCoordinate.value.x, wrapped.coordinate.value.x, wrapped.wrapOffset.x);
        wrapAxis(gridParams, cellCoordinate.value.y, wrapped.coordinate.value.y, wrapped.wrapOffset.y);

        return wrapped;
    }

    static void wrapAxis(GridParams gridParams, int coordinate, out int wrappedCoordinate, out float offset)
    {
        int gridLength = int(gridParams.gridLength);

        if (coordinate < 0)
        {
            wrappedCoordinate = coordinate + gridLength;
            offset = -gridParams.gridWorldSize;
        }
        else if (coordinate >= gridLength)
        {
            wrappedCoordinate = coordinate - gridLength;
            offset = gridParams.gridWorldSize;
        }
        else
        {
            wrappedCoordinate = coordinate;
            offset = 0.0;
        }
    }
};

// index of a particle slot in the grid
struct GridSlotIndex
{
    uint value;

    static GridSlotIndex fromCellIndexAndSlotIndexInCell(GridParams gridParams, uint cellCapacity, CellIndex cellIndex, uint slotIndexInCell)
    {
        return GridSlotIndex(cellIndex.value * cellCapacity + slotIndexInCell);
    }

    Particle retrieve<T : IArray<Particle>>(T array)
    {
        return array[value];
    }
}
