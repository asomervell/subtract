locals {
  cluster_policies = toset([
    "AmazonEKSClusterPolicy",
    "AmazonEKSComputePolicy",
    "AmazonEKSBlockStoragePolicyV2",
    "AmazonEKSLoadBalancingPolicy",
    "AmazonEKSNetworkingPolicy",
  ])
  node_policies = {
    node = "AmazonEKSWorkerNodeMinimalPolicy"
    ecr  = "AmazonEC2ContainerRegistryPullOnly"
  }
  managed_policy   = "arn:${data.aws_partition.current.partition}:iam::aws:policy"
  auto_node_policy = "arn:${data.aws_partition.current.partition}:eks::aws:cluster-access-policy/AmazonEKSAutoNodePolicy"
}

resource "aws_iam_role" "cluster" {
  name = "${local.project}-eks"
  assume_role_policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect    = "Allow"
      Principal = { Service = "eks.amazonaws.com" }
      Action    = ["sts:AssumeRole", "sts:TagSession"]
    }]
  })
}

resource "aws_iam_role_policy_attachment" "cluster" {
  for_each   = local.cluster_policies
  role       = aws_iam_role.cluster.name
  policy_arn = "${local.managed_policy}/${each.value}"
}

resource "aws_iam_role_policy" "cluster_tags" {
  name = "tag-subtract-poc-resources"
  role = aws_iam_role.cluster.name
  policy = jsonencode({
    Version = "2012-10-17"
    Statement = [
      {
        Sid      = "TaggedComputeCreation"
        Effect   = "Allow"
        Action   = ["ec2:CreateFleet", "ec2:RunInstances", "ec2:CreateLaunchTemplate", "ec2:CreateNetworkInterface"]
        Resource = "*"
        Condition = {
          StringEquals = {
            "aws:RequestTag/eks:eks-cluster-name" = local.project
            "aws:RequestTag/Project"              = local.project
          }
        }
      },
      {
        Sid      = "TaggedVolumeCreation"
        Effect   = "Allow"
        Action   = ["ec2:CreateVolume"]
        Resource = "arn:${data.aws_partition.current.partition}:ec2:${local.region}:${var.expected_account_id}:volume/*"
        Condition = {
          StringEquals = {
            "aws:RequestTag/eks:eks-cluster-name" = local.project
            "aws:RequestTag/Project"              = local.project
          }
        }
      },
      {
        Sid      = "SetProjectAccountingTag"
        Effect   = "Allow"
        Action   = "ec2:CreateTags"
        Resource = "arn:${data.aws_partition.current.partition}:ec2:${local.region}:${var.expected_account_id}:*"
        Condition = {
          StringEquals = {
            "aws:ResourceTag/eks:eks-cluster-name" = local.project
            "aws:RequestTag/Project"               = local.project
          }
        }
      }
    ]
  })
}

resource "aws_iam_role" "nodes" {
  for_each = toset(["sandbox", "platform"])
  name     = "${local.project}-${each.key}-node"
  assume_role_policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect    = "Allow"
      Principal = { Service = "ec2.amazonaws.com" }
      Action    = "sts:AssumeRole"
    }]
  })
}

resource "aws_iam_role_policy_attachment" "nodes" {
  for_each = {
    for item in setproduct(keys(aws_iam_role.nodes), keys(local.node_policies)) :
    "${item[0]}-${item[1]}" => { pool = item[0], policy = local.node_policies[item[1]] }
  }

  role       = aws_iam_role.nodes[each.value.pool].name
  policy_arn = "${local.managed_policy}/${each.value.policy}"
}

resource "aws_cloudwatch_log_group" "eks" {
  name              = "/aws/eks/${local.project}/cluster"
  retention_in_days = 14
}

resource "aws_eks_cluster" "poc" {
  name                          = local.project
  role_arn                      = aws_iam_role.cluster.arn
  version                       = "1.36"
  bootstrap_self_managed_addons = false
  enabled_cluster_log_types     = ["api", "audit", "authenticator", "controllerManager", "scheduler"]

  access_config {
    authentication_mode = "API"
  }

  compute_config {
    enabled    = true
    node_pools = []
  }

  storage_config {
    block_storage { enabled = true }
  }

  kubernetes_network_config {
    ip_family         = "ipv4"
    service_ipv4_cidr = local.service_cidr
    elastic_load_balancing { enabled = true }
  }

  vpc_config {
    subnet_ids              = values(aws_subnet.private)[*].id
    endpoint_private_access = true
    endpoint_public_access  = false
  }

  depends_on = [
    aws_iam_role_policy_attachment.cluster,
    aws_iam_role_policy.cluster_tags,
    aws_cloudwatch_log_group.eks,
    aws_route_table_association.private,
  ]
}

resource "aws_vpc_security_group_ingress_rule" "relay_eks_api" {
  security_group_id            = aws_eks_cluster.poc.vpc_config[0].cluster_security_group_id
  referenced_security_group_id = aws_security_group.relay.id
  from_port                    = 443
  to_port                      = 443
  ip_protocol                  = "tcp"
}

resource "aws_eks_access_entry" "nodes" {
  for_each      = toset(keys(aws_iam_role.nodes))
  cluster_name  = aws_eks_cluster.poc.name
  principal_arn = aws_iam_role.nodes[each.key].arn
  type          = "EC2"
}

resource "aws_eks_access_policy_association" "nodes" {
  for_each      = aws_eks_access_entry.nodes
  cluster_name  = each.value.cluster_name
  principal_arn = each.value.principal_arn
  policy_arn    = local.auto_node_policy
  access_scope { type = "cluster" }
}

resource "aws_eks_access_entry" "operator" {
  cluster_name  = aws_eks_cluster.poc.name
  principal_arn = "arn:${data.aws_partition.current.partition}:iam::${var.expected_account_id}:role/OrganizationAccountAccessRole"
  type          = "STANDARD"
}

resource "aws_eks_access_policy_association" "operator" {
  cluster_name  = aws_eks_cluster.poc.name
  principal_arn = aws_eks_access_entry.operator.principal_arn
  policy_arn    = "arn:${data.aws_partition.current.partition}:eks::aws:cluster-access-policy/AmazonEKSClusterAdminPolicy"

  access_scope { type = "cluster" }
}

locals {
  service_cidr       = "172.20.0.0/16"
  node_class_subnets = [for subnet in values(aws_subnet.private) : { id = subnet.id }]
  node_groups = {
    sandbox  = aws_security_group.sandbox.id
    platform = aws_security_group.platform.id
  }
  bootstrap_documents = concat(
    [
      {
        apiVersion = "v1"
        kind       = "ConfigMap"
        metadata   = { name = "amazon-vpc-cni", namespace = "kube-system" }
        data       = { "enable-network-policy-controller" = "true" }
      },
      {
        apiVersion = "networking.k8s.aws/v1alpha1"
        kind       = "ClusterNetworkPolicy"
        metadata   = { name = "subtract-coredns" }
        spec = {
          tier     = "Admin"
          priority = 1
          subject  = { namespaces = { matchLabels = {} } }
          egress = [{
            name   = "allow-coredns"
            action = "Accept"
            to     = [{ networks = ["${cidrhost(local.service_cidr, 10)}/32"] }]
            ports = [
              { portNumber = { protocol = "UDP", port = 53 } },
              { portNumber = { protocol = "TCP", port = 53 } },
            ]
          }]
        }
      },
    ],
    [for pool, group in local.node_groups : {
      apiVersion = "eks.amazonaws.com/v1"
      kind       = "NodeClass"
      metadata   = { name = "${local.project}-${pool}" }
      spec = {
        role                = aws_iam_role.nodes[pool].name
        subnetSelectorTerms = local.node_class_subnets
        securityGroupSelectorTerms = [
          { id = aws_eks_cluster.poc.vpc_config[0].cluster_security_group_id },
          { id = group },
        ]
        networkPolicy = pool == "sandbox" ? "DefaultDeny" : "DefaultAllow"
        tags          = local.tags
      }
    }],
    [
      {
        apiVersion = "karpenter.sh/v1"
        kind       = "NodePool"
        metadata   = { name = "${local.project}-platform" }
        spec = {
          replicas = 1
          limits   = { nodes = 2 }
          template = {
            metadata = { labels = { "subtractos.com/pool" = "platform" } }
            spec = {
              nodeClassRef = { group = "eks.amazonaws.com", kind = "NodeClass", name = "${local.project}-platform" }
              requirements = [
                { key = "karpenter.sh/capacity-type", operator = "In", values = ["on-demand"] },
                { key = "node.kubernetes.io/instance-type", operator = "In", values = ["m8g.large"] },
              ]
            }
          }
        }
      },
      {
        apiVersion = "karpenter.sh/v1"
        kind       = "NodePool"
        metadata   = { name = "${local.project}-sandbox" }
        spec = {
          limits = { cpu = tostring(8 * var.sandbox_node_limit), memory = "${32 * var.sandbox_node_limit}Gi" }
          disruption = {
            consolidationPolicy = "WhenEmpty"
            consolidateAfter    = "5m"
          }
          template = {
            metadata = { labels = { "subtractos.com/pool" = "sandbox" } }
            spec = {
              nodeClassRef = { group = "eks.amazonaws.com", kind = "NodeClass", name = "${local.project}-sandbox" }
              taints       = [{ key = "subtractos.com/pool", value = "sandbox", effect = "NoSchedule" }]
              requirements = [
                { key = "karpenter.sh/capacity-type", operator = "In", values = ["on-demand"] },
                { key = "node.kubernetes.io/instance-type", operator = "In", values = ["m8g.2xlarge"] },
              ]
            }
          }
        }
      },
      {
        apiVersion = "v1"
        kind       = "Namespace"
        metadata   = { name = "subtract-platform", labels = { "subtractos.com/purpose" = "platform" } }
      },
      {
        apiVersion = "apps/v1"
        kind       = "Deployment"
        metadata   = { name = "sandbox-warm", namespace = "subtract-platform" }
        spec = {
          replicas = 1
          selector = { matchLabels = { "app.kubernetes.io/name" = "subtract-sandbox-warm" } }
          template = {
            metadata = { labels = { "app.kubernetes.io/name" = "subtract-sandbox-warm" } }
            spec = {
              runtimeClassName             = "isolated-sandbox"
              automountServiceAccountToken = false
              nodeSelector                 = { "subtractos.com/pool" = "sandbox" }
              tolerations                  = [{ key = "subtractos.com/pool", operator = "Equal", value = "sandbox", effect = "NoSchedule" }]
              containers = [{
                name    = "warm"
                image   = "public.ecr.aws/amazonlinux/amazonlinux:2023"
                command = ["sleep", "infinity"]
                resources = {
                  requests = { cpu = "50m", memory = "64Mi" }
                  limits   = { cpu = "50m", memory = "64Mi" }
                }
                securityContext = {
                  allowPrivilegeEscalation = false
                  runAsNonRoot             = true
                  runAsUser                = 65532
                  capabilities             = { drop = ["ALL"] }
                }
              }]
            }
          }
        }
      },
    ],
  )
}

output "kubernetes_bootstrap" {
  description = "Apply via the new account's SSM tunnel to the private EKS API."
  value       = join("---\n", [for document in local.bootstrap_documents : yamlencode(document)])
}
