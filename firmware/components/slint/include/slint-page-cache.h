#pragma once
#include <algorithm>
#include <array>
#include <cstring>
#include <span>

struct SlintPageOffset {
  int x = 0, y = 0;
};

// Compose into an internal DMA row; odd seams never become panel windows.
template <class Pixel>
void slint_compose_page_row(std::span<Pixel> row, int y, int width, int height,
                            const std::array<std::span<const Pixel>, 2> &images,
                            const std::array<SlintPageOffset, 2> &offsets, Pixel background) {
  std::fill(row.begin(), row.end(), background);
  for (size_t i = 0; i < images.size(); ++i) {
    const int source_y = y - offsets[i].y;
    if (source_y < 0 || source_y >= height)
      continue;
    const int left = std::max(0, offsets[i].x);
    const int right = std::min(width, width + offsets[i].x);
    if (right <= left)
      continue;
    std::memcpy(row.data() + left, images[i].data() + source_y * width + left - offsets[i].x,
                size_t(right - left) * sizeof(Pixel));
  }
}
