#include <stdio.h>

int main()
{
    int x = 2,
        y = 6;

    // Start Semantic Matching
    if (x > 1)
    {
        if (y < 5)
        {
            printf("Inside\n");
        }
    }
    // End Semantic Matching

    return 0;
}

int clamp(int x, int lo, int hi) {
    if (x < lo) {
        return lo;
    } else if (x > hi) {
        return hi;
    }
    return x;
}