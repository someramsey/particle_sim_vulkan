#ifndef GRID_GLSL
#define GRID_GLSL

struct GridParams
{
    float cellWorldSize;
    float gridWorldSize;
    uint gridLength;
};

struct CellIndex
{
    uint value;
};

struct CellCoordinate
{
    ivec2 value;
};

struct WrappedCellCoordinate
{
    CellCoordinate coordinate;
    vec2 wrapOffset;
};

// index of a particle slot in the grid
struct GridSlotIndex
{
    uint value;
};

CellIndex cellCoordinateToCellIndex(GridParams grid, CellCoordinate coordinate)
{
    return CellIndex(uint(coordinate.value.y) * grid.gridLength + uint(coordinate.value.x));
}

CellCoordinate worldPositionToCellCoordinate(GridParams grid, vec2 worldPosition)
{
    return CellCoordinate(min(ivec2(worldPosition / grid.cellWorldSize), ivec2(int(grid.gridLength) - 1)));
}

CellCoordinate cellIndexToCellCoordinate(GridParams grid, uint cellIndex)
{
    return CellCoordinate(ivec2(cellIndex % grid.gridLength, cellIndex / grid.gridLength));
}

vec2 unwrapWorldPosition(WrappedCellCoordinate wrapped, vec2 worldPosition)
{
    return worldPosition + wrapped.wrapOffset;
}

void wrapAxis(GridParams grid, int coordinate, out int wrappedCoordinate, out float offset)
{
    int gridLength = int(grid.gridLength);

    if (coordinate < 0)
    {
        wrappedCoordinate = coordinate + gridLength;
        offset = -grid.gridWorldSize;
    }
    else if (coordinate >= gridLength)
    {
        wrappedCoordinate = coordinate - gridLength;
        offset = grid.gridWorldSize;
    }
    else
    {
        wrappedCoordinate = coordinate;
        offset = 0.0;
    }
}

WrappedCellCoordinate wrapCellCoordinate(GridParams grid, CellCoordinate cell)
{
    WrappedCellCoordinate wrapped;

    wrapAxis(grid, cell.value.x, wrapped.coordinate.value.x, wrapped.wrapOffset.x);
    wrapAxis(grid, cell.value.y, wrapped.coordinate.value.y, wrapped.wrapOffset.y);

    return wrapped;
}

GridSlotIndex gridSlotIndex(uint cellCapacity, CellIndex cellIndex, uint slotIndexInCell)
{
    return GridSlotIndex(cellIndex.value * cellCapacity + slotIndexInCell);
}

#endif
