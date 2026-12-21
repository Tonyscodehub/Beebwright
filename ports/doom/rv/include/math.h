#pragma once
double fabs(double x); double sqrt(double x); double pow(double a, double b);
double floor(double x); double ceil(double x); double sin(double x); double cos(double x);
double atan(double x); double atan2(double y, double x); double log(double x); double exp(double x);
float fabsf(float x); float sqrtf(float x); float floorf(float x); float powf(float a, float b);
double fmod(double a, double b); double round(double x);
#define M_PI 3.14159265358979323846
#define INFINITY (__builtin_inff())
#define NAN (__builtin_nanf(""))
