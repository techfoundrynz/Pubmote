#include "slint-page-cache.h"
#include <cassert>
#include <vector>

int main() {
  constexpr int width = 13, height = 9;
  std::array<std::vector<int>, 2> images;
  for (int p = 0; p < 2; ++p) {
    images[p].resize(width * height);
    for (int y = 0; y < height; ++y)
      for (int x = 0; x < width; ++x)
        images[p][y * width + x] = 10000 * (p + 1) + y * width + x;
  }
  const auto saved = images;
  const std::array<std::span<const int>, 2> sources{images[0], images[1]};
  for (int rotation = 0; rotation < 4; ++rotation) {
    for (int direction : {-1, 1}) {
      for (int distance = 1; distance <= 3; ++distance) {
        for (int travel = -2; travel <= 3 * width + 2; ++travel) {
          const auto offset = [&](int x) -> SlintPageOffset {
            switch (rotation) {
            case 1:
              return {0, x};
            case 2:
              return {-x, 0};
            case 3:
              return {0, -x};
            default:
              return {x, 0};
            }
          };
          const std::array<SlintPageOffset, 2> offsets{offset(-direction * travel),
                                                       offset(direction * (distance * width - travel))};
          for (int y = 0; y < height; ++y) {
            std::vector<int> guarded(width + 2, -77);
            auto row = std::span<int>(guarded).subspan(1, width);
            slint_compose_page_row(row, y, width, height, sources, offsets, -1);
            assert(guarded.front() == -77 && guarded.back() == -77);
            for (int x = 0; x < width; ++x) {
              int expected = -1;
              for (int p = 0; p < 2; ++p) {
                const int sx = x - offsets[p].x, sy = y - offsets[p].y;
                if (sx >= 0 && sx < width && sy >= 0 && sy < height)
                  expected = 10000 * (p + 1) + sy * width + sx;
              }
              assert(row[x] == expected);
            }
          }
        }
      }
    }
  }
  assert(images == saved);
}
