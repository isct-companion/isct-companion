#include <android/log.h>
#include <jni.h>
#include <mln/style/layers/custom_layer_host.hpp>
#include <mln/style/layers/vulkan/custom_layer_render_parameters.hpp>

#include <array>
#include <cmath>
#include <numbers>
#include <vector>

namespace {

constexpr uint32_t vertexShader[] =
#include "outline.vert.inc"
;
constexpr uint32_t fragmentShader[] =
#include "outline.frag.inc"
;

using Vec4 = std::array<float, 4>;
struct Point { double x, y; };
struct Segment { Point a, b; };
struct Stroke {
    Vec4 a, b, color;
    std::array<float, 2> viewport, rotation;
};

Point mercator(double longitude, double latitude) {
    const double radians = latitude * std::numbers::pi / 180.0;
    return {(longitude + 180.0) / 360.0, (1.0 - std::asinh(std::tan(radians)) / std::numbers::pi) / 2.0};
}

template<size_t N>
VkShaderModule shader(VkDevice device, const uint32_t (&code)[N]) {
    VkShaderModuleCreateInfo info{VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO};
    info.codeSize = sizeof(code);
    info.pCode = code;
    VkShaderModule module{};
    if (vkCreateShaderModule(device, &info, nullptr, &module) != VK_SUCCESS) return VK_NULL_HANDLE;
    return module;
}

VkPipeline createPipeline(VkDevice device, VkRenderPass pass, VkPipelineLayout layout) {
    VkShaderModule vert = shader(device, vertexShader);
    VkShaderModule frag = shader(device, fragmentShader);
    VkPipeline pipeline{};
    if (vert && frag) {
        VkPipelineShaderStageCreateInfo stages[] = {
            {.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
             .stage = VK_SHADER_STAGE_VERTEX_BIT, .module = vert, .pName = "main"},
            {.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
             .stage = VK_SHADER_STAGE_FRAGMENT_BIT, .module = frag, .pName = "main"},
        };
        VkPipelineVertexInputStateCreateInfo input{VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO};
        VkPipelineInputAssemblyStateCreateInfo assembly{VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO};
        assembly.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_STRIP;
        VkPipelineViewportStateCreateInfo viewport{VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO};
        viewport.viewportCount = viewport.scissorCount = 1;
        VkPipelineRasterizationStateCreateInfo raster{VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO};
        raster.lineWidth = 1.0f;
        VkPipelineMultisampleStateCreateInfo samples{VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO};
        samples.rasterizationSamples = VK_SAMPLE_COUNT_1_BIT;
        VkPipelineDepthStencilStateCreateInfo depth{VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO};
        VkPipelineColorBlendAttachmentState attachment{};
        attachment.colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT |
                                    VK_COLOR_COMPONENT_B_BIT | VK_COLOR_COMPONENT_A_BIT;
        VkPipelineColorBlendStateCreateInfo blend{VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO};
        blend.attachmentCount = 1;
        blend.pAttachments = &attachment;
        VkDynamicState states[] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
        VkPipelineDynamicStateCreateInfo dynamic{VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO};
        dynamic.dynamicStateCount = 2;
        dynamic.pDynamicStates = states;
        VkGraphicsPipelineCreateInfo info{VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO};
        info.stageCount = 2;
        info.pStages = stages;
        info.pVertexInputState = &input;
        info.pInputAssemblyState = &assembly;
        info.pViewportState = &viewport;
        info.pRasterizationState = &raster;
        info.pMultisampleState = &samples;
        info.pDepthStencilState = &depth;
        info.pColorBlendState = &blend;
        info.pDynamicState = &dynamic;
        info.layout = layout;
        info.renderPass = pass;
        if (vkCreateGraphicsPipelines(device, VK_NULL_HANDLE, 1, &info, nullptr, &pipeline) != VK_SUCCESS) {
            pipeline = VK_NULL_HANDLE;
        }
    }
    vkDestroyShaderModule(device, vert, nullptr);
    vkDestroyShaderModule(device, frag, nullptr);
    return pipeline;
}

class Outline final : public mln::style::CustomLayerHost {
public:
    Outline(const std::vector<double>& coordinates, double meters, Vec4 color)
        : meters(meters), color(color) {
        segments.reserve(coordinates.size() / 4);
        for (size_t i = 0; i < coordinates.size(); i += 4) {
            segments.push_back({mercator(coordinates[i], coordinates[i + 1]),
                                mercator(coordinates[i + 2], coordinates[i + 3])});
        }
    }

    void initialize(const mln::style::CustomLayerInitParameters&) override {}

    void render(const mln::style::CustomLayerRenderParameters& frame) override {
        const auto& vk = static_cast<const mln::style::vulkan::CustomLayerRenderParameters&>(frame);
        if (!device) {
            device = vk.device;
            VkPushConstantRange range{VK_SHADER_STAGE_VERTEX_BIT, 0, sizeof(Stroke)};
            VkPipelineLayoutCreateInfo info{VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO};
            info.pushConstantRangeCount = 1;
            info.pPushConstantRanges = &range;
            if (vkCreatePipelineLayout(device, &info, nullptr, &layout) == VK_SUCCESS) {
                pipeline = createPipeline(device, vk.renderPass, layout);
            }
            if (!pipeline) __android_log_print(ANDROID_LOG_ERROR, "CampusMap", "Cannot create reference outline pipeline");
        }
        if (!pipeline) return;

        const auto& m = frame.projectionMatrix;
        const double world = 512.0 * std::exp2(frame.zoom);
        // MapLibre's world transform takes zoom-scaled Mercator pixels in XY
        // and metres in Z. Keep double precision until the camera translation cancels.
        auto project = [&](const Point& p) {
            Vec4 result;
            for (int i = 0; i < 4; ++i) {
                result[i] = static_cast<float>(m[i] * (p.x * world) + m[4 + i] * (p.y * world) + m[8 + i] * meters + m[12 + i]);
            }
            return result;
        };
        Stroke stroke{.color = color,
                      .viewport = {static_cast<float>(frame.width), static_cast<float>(frame.height)},
                      .rotation = {std::cos(vk.screenPreRotationRadiansClockwise), std::sin(vk.screenPreRotationRadiansClockwise)}};
        vkCmdBindPipeline(vk.commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
        for (const auto& segment : segments) {
            stroke.a = project(segment.a);
            stroke.b = project(segment.b);
            if (stroke.a[3] <= 0 || stroke.b[3] <= 0) continue;
            vkCmdPushConstants(vk.commandBuffer, layout, VK_SHADER_STAGE_VERTEX_BIT, 0, sizeof(stroke), &stroke);
            vkCmdDraw(vk.commandBuffer, 4, 1, 0, 0);
        }
    }

    void deinitialize() override {
        if (device) {
            // A removed floor can still have draws in the device queue.
            vkDeviceWaitIdle(device);
            vkDestroyPipeline(device, pipeline, nullptr);
            vkDestroyPipelineLayout(device, layout, nullptr);
        }
        contextLost();
    }

    void contextLost() override {
        device = VK_NULL_HANDLE;
        layout = VK_NULL_HANDLE;
        pipeline = VK_NULL_HANDLE;
    }

private:
    std::vector<Segment> segments;
    double meters;
    Vec4 color;
    VkDevice device{};
    VkPipelineLayout layout{};
    VkPipeline pipeline{};
};
} // namespace

extern "C" JNIEXPORT jlong JNICALL
Java_app_isctcompanion_features_map_OutlineHost_create(JNIEnv* env, jobject, jdoubleArray coords,
                                                           jdouble meters, jfloat red, jfloat green, jfloat blue) {
    std::vector<double> points(env->GetArrayLength(coords));
    if (!points.empty()) env->GetDoubleArrayRegion(coords, 0, static_cast<jsize>(points.size()), points.data());
    // CustomLayer takes sole ownership of the host in its JNI constructor.
    return reinterpret_cast<jlong>(new Outline(points, meters, {red, green, blue, 1.0f}));
}
